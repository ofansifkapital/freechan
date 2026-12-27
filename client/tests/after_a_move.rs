//! Reading and sending after a move, with a stand-in for a Freenet node that runs the real rules.
use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{hide, tag_list, testing::*};
use freechan_user_shard::UserShardState;
use freenet_stdlib::client_api::*;
use freenet_stdlib::prelude::*;
use futures::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio_tungstenite::tungstenite::Message;

struct Held {
    key: ContractKey,
    program: Vec<u8>,
    settings: Vec<u8>,
    state: Vec<u8>,
}
type Store = Arc<Mutex<HashMap<ContractInstanceId, Held>>>;

fn code_of(program: &str, version: &str) -> Vec<u8> {
    format!("{program}{version}").into_bytes()
}

fn update(program: &[u8], settings: &[u8], state: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let it = [new].into_iter();
    if program.starts_with(b"index") {
        updated::<IndexState>(settings, state, it)
    } else if program.starts_with(b"thread") {
        updated::<ThreadShardState>(settings, state, it)
    } else {
        updated::<UserShardState>(settings, state, it)
    }
}

async fn node() -> (String, Store) {
    let store: Store = Default::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let all = store.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let store = all.clone();
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
                while let Some(Ok(message)) = ws.next().await {
                    let Message::Binary(bytes) = message else {
                        continue;
                    };
                    let Ok(request) = bincode::deserialize::<ClientRequest>(&bytes) else {
                        continue;
                    };
                    let ClientRequest::ContractOp(request) = request else {
                        break;
                    };
                    let answer: Result<HostResponse, ClientError> = {
                        let mut store = store.lock().unwrap();
                        match request {
                            ContractRequest::Get { key, .. } => {
                                Ok(HostResponse::ContractResponse(match store.get(&key) {
                                    Some(h) => ContractResponse::GetResponse {
                                        key: h.key,
                                        contract: None,
                                        state: WrappedState::new(h.state.clone()),
                                    },
                                    None => ContractResponse::NotFound { instance_id: key },
                                }))
                            }
                            ContractRequest::Put {
                                contract, state, ..
                            } => {
                                let key = contract.key();
                                let ContractContainer::Wasm(ContractWasmAPIVersion::V1(c)) =
                                    &contract
                                else {
                                    panic!()
                                };
                                let (program, settings) =
                                    (c.code().data().to_vec(), c.params().as_ref().to_vec());
                                let old = store
                                    .get(key.id())
                                    .map(|h| h.state.clone())
                                    .unwrap_or_default();
                                let new =
                                    update(&program, &settings, &old, state.as_ref()).unwrap();
                                store.insert(
                                    *key.id(),
                                    Held {
                                        key,
                                        program,
                                        settings,
                                        state: new,
                                    },
                                );
                                Ok(HostResponse::ContractResponse(
                                    ContractResponse::PutResponse { key },
                                ))
                            }
                            ContractRequest::Update {
                                key,
                                data: UpdateData::Delta(data),
                            } => match store.get_mut(key.id()) {
                                Some(h) => {
                                    h.state =
                                        update(&h.program, &h.settings, &h.state, data.as_ref())
                                            .unwrap();
                                    Ok(HostResponse::ContractResponse(
                                        ContractResponse::UpdateResponse {
                                            key,
                                            summary: StateSummary::from(vec![]),
                                        },
                                    ))
                                }
                                None => Err("missing contract".to_string().into()),
                            },
                            _ => panic!("not expected"),
                        }
                    };
                    ws.send(Message::Binary(bincode::serialize(&answer).unwrap().into()))
                        .await
                        .unwrap();
                }
            });
        }
    });
    (address, store)
}

fn contracts(version: &str) -> Contracts {
    let hash = |p| ContractCode::from(code_of(p, version)).hash_str();
    Contracts {
        index: hash("index"),
        thread: hash("thread"),
        profile: hash("profile"),
    }
}
fn old_board() -> Board {
    Board {
        contracts: contracts("1"),
        ..board()
    }
}
fn new_board() -> Board {
    Board {
        contracts: contracts("2"),
        earlier: vec![contracts("1")],
        ..board()
    }
}
async fn code1(p: &'static str) -> Result<Vec<u8>, String> {
    Ok(code_of(p, "1"))
}
async fn code2(p: &'static str) -> Result<Vec<u8>, String> {
    Ok(code_of(p, "2"))
}

/// The old board: a thread, and a reply by member 2 who calls themselves "alice".
async fn old(server: &str) -> (PostV2, PostV2) {
    let mut n = Node::connect(server).await.unwrap();
    let front = IndexState {
        tags: Some(tag_list(&admin(), 1, &["books"])),
        ..Default::default()
    };
    deliver(&mut n, &old_board(), &code1, &List::Front, &front)
        .await
        .unwrap();
    let op = first_post(&member(1), "first", 1_798_000_000, &["books"]);
    send(&mut n, &old_board(), code1, &op).await.unwrap();
    let mut body = reply(&member(2), op.post_id(), "answer", 1_798_000_001).body;
    body.nickname = Some("alice".into());
    let answer = member(2).write(body);
    send(&mut n, &old_board(), code1, &answer).await.unwrap();
    assert_eq!(
        nickname(&mut n, &old_board(), code1, member(2).id())
            .await
            .unwrap(),
        Some("alice".into())
    );
    (op, answer)
}

async fn profile(n: &mut Node) -> Option<UserShardState> {
    n.read(new_board().profile(member(2).id()).id())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_login_carries_the_profile() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    assert_eq!(
        nickname(&mut n, &new_board(), code2, member(2).id())
            .await
            .unwrap(),
        Some("alice".into())
    );
    assert_eq!(profile(&mut n).await.unwrap().notes.len(), 1);
}

#[tokio::test]
async fn it_does_so_too_after_the_admin_hid_a_post() {
    let (server, _s) = node().await;
    let (op, _) = old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    // As `change_profile` of freechan-admin does it: `hide` of one other post of this member.
    let other = reply(&member(2), op.post_id(), "bad", 5);
    let record = UserShardState::from_change(DeltaPayload::Tombstone(hide(
        &admin(),
        other.post_id(),
        3,
        "x",
    )))
    .unwrap();
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &ProfileBox(member(2).id()),
        &record,
    )
    .await
    .unwrap();
    let name = nickname(&mut n, &new_board(), code2, member(2).id())
        .await
        .unwrap();
    assert_eq!(name, Some("alice".into()));
}

#[tokio::test]
async fn it_does_so_too_when_a_stranger_made_an_empty_profile() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &ProfileBox(member(2).id()),
        &UserShardState::default(),
    )
    .await
    .unwrap();
    let name = nickname(&mut n, &new_board(), code2, member(2).id())
        .await
        .unwrap();
    assert_eq!(name, Some("alice".into()));
}

#[tokio::test]
async fn a_reply_arrives_when_a_stranger_made_an_empty_thread_box() {
    let (server, _s) = node().await;
    let (op, _) = old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    let place = ThreadBox(op.post_id());
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &place,
        &ThreadShardState::default(),
    )
    .await
    .unwrap();
    let post = reply(&member(2), op.post_id(), "new", 1_798_000_009);
    send(&mut n, &new_board(), code2, &post).await.unwrap();
}

#[tokio::test]
async fn a_first_post_arrives_when_a_stranger_made_an_empty_front_page() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &List::Front,
        &IndexState::default(),
    )
    .await
    .unwrap();
    let post = first_post(&member(2), "new", 1_798_000_009, &["books"]);
    send(&mut n, &new_board(), code2, &post).await.unwrap();
}

#[tokio::test]
async fn an_empty_box_from_a_move_in_between_does_not_hide_the_older_one() {
    let (server, _s) = node().await;
    let (op, _) = old(&server).await;
    let (n, middle) = (&mut Node::connect(&server).await.unwrap(), new_board());
    let place = ThreadBox(op.post_id());
    deliver(n, &middle, &code2, &place, &Default::default())
        .await
        .unwrap();
    deliver(n, &middle, &code2, &List::Front, &Default::default())
        .await
        .unwrap();
    let board = Board {
        contracts: contracts("3"),
        earlier: vec![contracts("2"), contracts("1")],
        ..board()
    };
    let code3 = async |program| Ok(code_of(program, "3"));
    let post = reply(&member(2), op.post_id(), "new", 1_798_000_009);
    send(n, &board, code3, &post).await.unwrap();
}
