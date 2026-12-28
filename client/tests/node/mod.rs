//! A stand-in for a Freenet node that runs the real rules, and boards on it.

use freechan_client::*;
use freechan_common::v2::updated;
use freechan_index::IndexState;
use freechan_reputation::ReputationState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::testing::board;
use freechan_user_shard::UserShardState;
use freenet_stdlib::client_api::*;
use freenet_stdlib::prelude::*;
use futures::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio_tungstenite::tungstenite::Message;

pub struct Held {
    key: ContractKey,
    program: Vec<u8>,
    settings: Vec<u8>,
    state: Vec<u8>,
}
pub type Store = Arc<Mutex<HashMap<ContractInstanceId, Held>>>;

pub fn code_of(program: &str, version: &str) -> Vec<u8> {
    format!("{program}{version}").into_bytes()
}

fn update(program: &[u8], settings: &[u8], state: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let it = [new].into_iter();
    if program.starts_with(b"index") {
        updated::<IndexState>(settings, state, it)
    } else if program.starts_with(b"thread") {
        updated::<ThreadShardState>(settings, state, it)
    } else if program.starts_with(b"reputation") {
        updated::<ReputationState>(settings, state, it)
    } else {
        updated::<UserShardState>(settings, state, it)
    }
}

pub async fn node() -> (String, Store) {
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

pub fn contracts(version: &str) -> Contracts {
    let hash = |p| ContractCode::from(code_of(p, version)).hash_str();
    Contracts {
        index: hash("index"),
        thread: hash("thread"),
        profile: hash("profile"),
        reputation: Some(hash("reputation")),
    }
}
/// From before the reputation box.
pub fn old_board() -> Board {
    Board {
        contracts: Contracts {
            reputation: None,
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
