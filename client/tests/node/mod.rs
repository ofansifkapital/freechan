//! A stand-in for a Freenet node that runs the real rules, and boards on it.

// Not every test needs all of it.
#![allow(dead_code)]

use freechan_client::*;
use freechan_common::v2::{is_valid, updated};
use freechan_delegate::{hear, Act, CHANGED, DONE, FAILED, NOTE, NO_NOTE};
use freechan_index::IndexState;
use freechan_profile::ProfileState;
use freechan_reputation::ReputationState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::testing::board;
use freenet_stdlib::client_api::{DelegateError, *};
use freenet_stdlib::prelude::*;
use futures::{SinkExt, StreamExt};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio_tungstenite::tungstenite::Message;

pub struct Held {
    key: ContractKey,
    program: Vec<u8>,
    settings: Vec<u8>,
    state: Vec<u8>,
}
pub type Store = Arc<Mutex<HashMap<ContractInstanceId, Held>>>;

/// The delegates of a node, which all run the rules of `freechan-delegate`.
#[derive(Default)]
pub struct Delegates {
    /// With the boxes that they subscribe to.
    pub registered: HashMap<DelegateKey, Option<ContractInstanceId>>,
    /// Freenet leaves these behind when a delegate is removed.
    pub notes: HashMap<DelegateKey, Vec<u8>>,
    /// Breaks each connection from this request on.
    pub breaks_at: Option<usize>,
    pub requests: usize,
    /// The client is a web page, so removing a delegate does nothing, although the node says yes.
    pub by_page: bool,
    /// Freenet 1.0.0 cannot end the subscription of a delegate.
    pub can_leave: bool,
    /// The disk is full, so no other note can be stored.
    pub full: bool,
    /// Their notes cannot be read. Freenet says that there is none, and refuses to write over it.
    pub damaged: HashSet<DelegateKey>,
    /// How often a box that nobody has should be changed. Freenet looks for it first, for seconds.
    pub searches: usize,
    /// Boxes that Freenet goes on looking for.
    pub sought: HashSet<ContractInstanceId>,
}

fn delegate(
    all: &mut Delegates,
    // On this connection. After a request that failed, Freenet refuses the next to the same delegate for a
    // while, or until it is registered again.
    failed: &mut HashSet<DelegateKey>,
    boxes: &HashMap<ContractInstanceId, Held>,
    request: DelegateRequest,
) -> Result<HostResponse, ClientError> {
    let said = |key, said: Option<Vec<u8>>| {
        let message = |said| ApplicationMessage::new(said).into();
        let values = said.into_iter().map(message).collect();
        Ok(HostResponse::DelegateResponse { key, values })
    };
    match request {
        DelegateRequest::RegisterDelegate { delegate, .. } => {
            let key = delegate.key().clone();
            all.registered.entry(key.clone()).or_default();
            failed.remove(&key);
            said(key, None)
        }
        DelegateRequest::UnregisterDelegate(key) => {
            if failed.contains(&key) {
                return Err("rate limited".to_string().into());
            }
            if !all.by_page {
                all.registered.remove(&key);
            }
            said(key, None)
        }
        DelegateRequest::ApplicationMessages {
            key,
            params,
            mut inbound,
        } => {
            if failed.contains(&key) {
                return Err("rate limited".to_string().into());
            }
            if !all.registered.contains_key(&key) {
                failed.insert(key.clone());
                return Err(ErrorKind::RequestError(RequestError::DelegateError(
                    DelegateError::Missing(key),
                ))
                .into());
            }
            let now = all.notes.get(&key).cloned();
            let known = |was: &[u8]| was == now.as_deref().unwrap_or_default();
            let answer = match hear(params.as_ref(), None, inbound.remove(0)).expect("an answer") {
                Act::Keep { was, .. } | Act::Forget { was } if !known(&was) => vec![CHANGED],
                Act::Keep { .. } if all.damaged.contains(&key) => {
                    [&[FAILED], &b"damaged"[..]].concat()
                }
                Act::Keep { note, .. } if all.full && now.as_ref() != Some(&note) => {
                    [&[FAILED], &b"full"[..]].concat()
                }
                Act::Keep { address, note, .. } => {
                    all.notes.insert(key.clone(), note);
                    let address = ContractInstanceId::new(address);
                    if boxes.contains_key(&address) {
                        all.registered.insert(key.clone(), Some(address));
                        vec![DONE]
                    } else {
                        [&[FAILED], &b"not found"[..]].concat()
                    }
                }
                Act::Read => match now {
                    Some(note) => [&[NOTE], &note[..]].concat(),
                    None => vec![NO_NOTE],
                },
                Act::Forget { .. } => {
                    all.notes.remove(&key);
                    all.damaged.remove(&key);
                    vec![DONE]
                }
                Act::Leave { .. } if now.is_some() => vec![CHANGED],
                Act::Leave { .. } if all.can_leave => {
                    all.registered.insert(key.clone(), None);
                    vec![DONE]
                }
                Act::Leave { .. } => {
                    failed.insert(key);
                    return Err("not implemented".to_string().into());
                }
                Act::Say(say) => say,
            };
            said(key, Some(answer))
        }
        _ => panic!("not expected"),
    }
}

/// Makes a box without a request. This stand-in does not take large ones.
pub fn insert(store: &Store, new: WrappedContract, state: Vec<u8>) {
    let (key, program) = (*new.key(), new.code().data().to_vec());
    let settings = new.params().as_ref().to_vec();
    let held = Held {
        key,
        program,
        settings,
        state,
    };
    store.lock().unwrap().insert(*key.id(), held);
}

pub fn code_of(program: &str, version: &str) -> Vec<u8> {
    format!("{program}{version}").into_bytes()
}

fn update(program: &[u8], settings: &[u8], state: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let it = [new].into_iter();
    if is_file(program) {
        Ok(state.to_vec())
    } else if program.starts_with(b"index") {
        updated::<IndexState>(settings, state, it)
    } else if program.starts_with(b"thread") {
        updated::<ThreadShardState>(settings, state, it)
    } else if program.starts_with(b"profile") {
        updated::<ProfileState>(settings, state, it)
    } else {
        updated::<ReputationState>(settings, state, it)
    }
}

/// A box of a file, or of something that is not ours at all.
fn is_file(program: &[u8]) -> bool {
    let ours = [&b"index"[..], b"thread", b"reputation", b"profile"];
    !ours.iter().any(|name| program.starts_with(name))
}

/// Freenet checks a new box as it is, and does not leave out what does not belong there.
fn check(program: &[u8], settings: &[u8], new: &[u8]) -> Result<(), String> {
    if is_file(program) {
        Ok(())
    } else if program.starts_with(b"index") {
        is_valid::<IndexState>(settings, new)
    } else if program.starts_with(b"thread") {
        is_valid::<ThreadShardState>(settings, new)
    } else if program.starts_with(b"profile") {
        is_valid::<ProfileState>(settings, new)
    } else {
        is_valid::<ReputationState>(settings, new)
    }
}

pub async fn node() -> (String, Store) {
    let (address, store, _) = node_with_delegates().await;
    (address, store)
}

pub async fn node_with_delegates() -> (String, Store, Arc<Mutex<Delegates>>) {
    let delegates: Arc<Mutex<Delegates>> = Default::default();
    let known = delegates.clone();
    let store: Store = Default::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let all = store.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let store = all.clone();
            let known = known.clone();
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
                let mut failed = HashSet::new();
                while let Some(Ok(message)) = ws.next().await {
                    let Message::Binary(bytes) = message else {
                        continue;
                    };
                    let Ok(request) = bincode::deserialize::<ClientRequest>(&bytes) else {
                        continue;
                    };
                    {
                        let mut known = known.lock().unwrap();
                        known.requests += usize::from(!matches!(request, ClientRequest::Close));
                        if known.breaks_at.is_some_and(|n| known.requests > n) {
                            break;
                        }
                    }
                    if let ClientRequest::ContractOp(ContractRequest::Get { key, .. }) = &request {
                        if known.lock().unwrap().sought.contains(key) {
                            continue;
                        }
                    }
                    let answer: Result<HostResponse, ClientError> = {
                        let mut store = store.lock().unwrap();
                        let request = match request {
                            ClientRequest::ContractOp(request) => Ok(request),
                            ClientRequest::DelegateOp(request) => Err(request),
                            _ => break,
                        };
                        match request {
                            Err(request) => {
                                let known = &mut known.lock().unwrap();
                                delegate(known, &mut failed, &store, request)
                            }
                            Ok(request) => match request {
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
                                    let old = store.get(key.id()).map(|h| h.state.clone());
                                    let new = match old {
                                        Some(old) => {
                                            update(&program, &settings, &old, state.as_ref())
                                        }
                                        None => check(&program, &settings, state.as_ref())
                                            .map(|()| state.as_ref().to_vec()),
                                    };
                                    new.map_err(|why| why.into()).map(|new| {
                                        let held = Held {
                                            key,
                                            program,
                                            settings,
                                            state: new,
                                        };
                                        store.insert(*key.id(), held);
                                        let yes = ContractResponse::PutResponse { key };
                                        HostResponse::ContractResponse(yes)
                                    })
                                }
                                ContractRequest::Update {
                                    key,
                                    data: UpdateData::Delta(data),
                                } => match store.get_mut(key.id()) {
                                    Some(h) => {
                                        h.state = update(
                                            &h.program,
                                            &h.settings,
                                            &h.state,
                                            data.as_ref(),
                                        )
                                        .unwrap();
                                        Ok(HostResponse::ContractResponse(
                                            ContractResponse::UpdateResponse {
                                                key,
                                                summary: StateSummary::from(vec![]),
                                            },
                                        ))
                                    }
                                    None => {
                                        known.lock().unwrap().searches += 1;
                                        Err("missing contract".to_string().into())
                                    }
                                },
                                _ => panic!("not expected"),
                            },
                        }
                    };
                    ws.send(Message::Binary(bincode::serialize(&answer).unwrap().into()))
                        .await
                        .unwrap();
                }
            });
        }
    });
    (address, store, delegates)
}

pub fn contracts(version: &str) -> Contracts {
    let hash = |p| ContractCode::from(code_of(p, version)).hash_str();
    Contracts {
        index: hash("index"),
        thread: hash("thread"),
        reputation: Some(hash("reputation")),
        profile: Some(hash("profile")),
    }
}
/// From before the reputation box and the profiles.
pub fn old_board() -> Board {
    Board {
        contracts: Contracts {
            reputation: None,
            profile: None,
            ..contracts("1")
        },
        ..board()
    }
}
pub fn new_board() -> Board {
    Board {
        contracts: contracts("2"),
        earlier: vec![old_board().contracts],
        ..board()
    }
}
pub async fn code2(p: &'static str) -> Result<Vec<u8>, String> {
    Ok(code_of(p, "2"))
}

/// What goes wrong with one request.
pub enum Trouble {
    /// The connection breaks after the request has arrived, and before the answer.
    NoAnswer,
    /// The box says yes, but leaves it all out.
    LeftOut,
}

/// The same node through a bad connection. The trouble is with the request number `n`, from 0, of
/// those that change a box (`true`) or read one.
pub async fn bad_line(node: &str, changes: bool, n: usize, trouble: Trouble) -> Node {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let to = node.replace("http", "ws");
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut client = tokio_tungstenite::accept_async(socket).await.unwrap();
        let (mut node, _) = tokio_tungstenite::connect_async(to).await.unwrap();
        let mut seen = 0;
        while let Some(Ok(message)) = client.next().await {
            let bytes = message.clone().into_data();
            let mut now = false;
            let mut false_yes = None;
            if let Ok(ClientRequest::ContractOp(request)) = bincode::deserialize(&bytes) {
                let of_that_kind = match &request {
                    ContractRequest::Update { .. } => changes,
                    ContractRequest::Get { .. } => !changes,
                    _ => false,
                };
                if of_that_kind {
                    now = seen == n;
                    seen += 1;
                }
                if let ContractRequest::Update { key, .. } = request {
                    let summary = StateSummary::from(vec![]);
                    false_yes = Some(ContractResponse::UpdateResponse { key, summary });
                }
            }
            if now && matches!(trouble, Trouble::LeftOut) {
                let yes = false_yes.map(HostResponse::ContractResponse).unwrap();
                let yes: Result<HostResponse, ClientError> = Ok(yes);
                let yes = Message::Binary(bincode::serialize(&yes).unwrap().into());
                client.send(yes).await.unwrap();
                continue;
            }
            node.send(message).await.unwrap();
            let answer = node.next().await.unwrap().unwrap();
            if now {
                return;
            }
            client.send(answer).await.unwrap();
        }
    });
    Node::connect(&address).await.unwrap()
}
