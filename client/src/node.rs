//! The connection to a Freenet node.

use freenet_stdlib::client_api::{
    ClientError, ClientRequest, ContractError, ContractRequest, ContractResponse,
    DelegateError as NoDelegate, DelegateRequest, ErrorKind, HostResponse, RequestError, WebApi,
};
use freenet_stdlib::prelude::*;
use serde::de::DeserializeOwned;
use std::{collections::HashMap, future::Future, time::Duration};

type Answer = Result<HostResponse, ClientError>;

/// For one answer. A slow network needs long for a large file.
pub(crate) const PATIENCE: Duration = Duration::from_secs(120);
/// Boxes to ask for at the same time.
const OPEN: usize = 32;

/// The hash of the program of a box, and its contents.
type Found = (CodeHash, Vec<u8>);

pub struct Node {
    api: WebApi,
    #[cfg(target_family = "wasm")]
    answers: futures::channel::mpsc::UnboundedReceiver<Answer>,
}

impl Node {
    /// `server` is an address such as `http://127.0.0.1:7509`.
    #[cfg(not(target_family = "wasm"))]
    pub async fn connect(server: &str) -> Result<Self, String> {
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(None)
            .max_frame_size(None);
        let (socket, _) =
            tokio_tungstenite::connect_async_with_config(url(server), Some(config), false)
                .await
                .map_err(|e| format!("cannot reach the Freenet node: {e}"))?;
        Ok(Self {
            api: WebApi::start(socket),
        })
    }

    /// `server` is an address such as `http://127.0.0.1:7509`.
    #[cfg(target_family = "wasm")]
    pub async fn connect(server: &str) -> Result<Self, String> {
        use futures::{channel::mpsc, StreamExt};
        use web_sys::wasm_bindgen::{closure::Closure, JsCast};
        let socket = web_sys::WebSocket::new(&url(server))
            .map_err(|e| format!("cannot reach the Freenet node: {e:?}"))?;
        let (answer, answers) = mpsc::unbounded();
        let (opened, mut open) = mpsc::unbounded::<Result<(), String>>();
        let (failed, broken, refused) = (opened.clone(), answer.clone(), opened.clone());
        let api = WebApi::start(
            socket.clone(),
            move |result| drop(answer.unbounded_send(result)),
            move |e| {
                let _ = failed.unbounded_send(Err(e.to_string()));
                let _ = broken.unbounded_send(Err(e.to_string().into()));
            },
            move || drop(opened.unbounded_send(Ok(()))),
        );
        // The library's own handler fails on the errors that browsers send.
        let failed = move || drop(refused.unbounded_send(Err("the connection failed".into())));
        let failed = Closure::once_into_js(failed);
        socket.set_onerror(Some(failed.unchecked_ref()));
        open.next().await.unwrap_or(Err("no answer".into()))?;
        Ok(Self { api, answers })
    }

    async fn send(&mut self, request: ContractRequest<'static>) -> Result<(), String> {
        self.send_any(ClientRequest::ContractOp(request)).await
    }

    async fn send_any(&mut self, request: ClientRequest<'static>) -> Result<(), String> {
        // Only queues it, and `next` sends it. The library's own `send` waits for ever when
        // answers wait to be read.
        #[cfg(not(target_family = "wasm"))]
        let sent = futures::SinkExt::start_send_unpin(&mut self.api, request);
        #[cfg(target_family = "wasm")]
        let sent = self.api.send(request).await;
        sent.map_err(|e| e.to_string())
    }

    /// Loses nothing when it is dropped before it is done.
    async fn next(&mut self) -> Answer {
        use futures::StreamExt;
        #[cfg(not(target_family = "wasm"))]
        let answer = std::future::poll_fn(|cx| {
            // A failure closes the connection, and that is an answer too.
            let _ = futures::SinkExt::poll_flush_unpin(&mut self.api, cx);
            self.api.poll_next_unpin(cx)
        });
        #[cfg(target_family = "wasm")]
        let answer = self.answers.next();
        let closed = || Err("the connection is closed".to_string().into());
        answer.await.unwrap_or_else(closed)
    }

    /// Makes a box. If Freenet has it already, this adds the contents to it.
    pub async fn put(&mut self, new: WrappedContract, contents: Vec<u8>) -> Result<(), String> {
        let address = *new.key();
        self.send(ContractRequest::Put {
            contract: ContractContainer::from(ContractWasmAPIVersion::V1(new)),
            state: WrappedState::new(contents),
            related_contracts: RelatedContracts::default(),
            subscribe: false,
            blocking_subscribe: false,
        })
        .await?;
        self.done(&address).await
    }

    /// Adds these contents to a box that Freenet has.
    pub async fn update(&mut self, address: ContractKey, contents: Vec<u8>) -> Result<(), String> {
        self.send(ContractRequest::Update {
            key: address,
            data: UpdateData::Delta(contents.into()),
        })
        .await?;
        self.done(&address).await
    }

    /// Waits for the answer to a change. An error does not say which change it is about, so send
    /// one at a time.
    async fn done(&mut self, address: &ContractKey) -> Result<(), String> {
        in_time(async {
            loop {
                match self.next().await.map_err(|e| e.to_string())? {
                    HostResponse::ContractResponse(
                        ContractResponse::PutResponse { key }
                        | ContractResponse::UpdateResponse { key, .. },
                    ) if key == *address => return Ok(()),
                    _ => {}
                }
            }
        })
        .await
    }

    /// Puts a delegate into the node. One that is there already keeps what it knows.
    pub async fn add_delegate(&mut self, delegate: &Delegate<'static>) -> Result<(), String> {
        // The node ignores the last two.
        let request = DelegateRequest::RegisterDelegate {
            delegate: DelegateContainer::Wasm(DelegateWasmAPIVersion::V1(delegate.clone())),
            cipher: [0; 32],
            nonce: [0; 24],
        };
        self.send_any(ClientRequest::DelegateOp(request)).await?;
        self.delegate_says(delegate.key(), |_| Some(()))
            .await
            .map(drop)
    }

    /// Removes a delegate, and ends what it subscribes to. Its secrets stay on the disk. For a web page,
    /// the node says yes, but does nothing.
    pub async fn remove_delegate(&mut self, delegate: &Delegate<'static>) -> Result<(), String> {
        let key = delegate.key();
        let request = DelegateRequest::UnregisterDelegate(key.clone());
        self.send_any(ClientRequest::DelegateOp(request)).await?;
        self.delegate_says(key, |_| Some(())).await.map(drop)
    }

    /// Sends a message to a delegate, and waits for the answer. `None` if the node does not have it.
    pub async fn tell_delegate(
        &mut self,
        delegate: &Delegate<'static>,
        message: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, String> {
        let message = ApplicationMessage::new(message);
        let request = DelegateRequest::ApplicationMessages {
            key: delegate.key().clone(),
            params: delegate.params().clone().into_owned(),
            inbound: vec![InboundDelegateMsg::ApplicationMessage(message)],
        };
        self.send_any(ClientRequest::DelegateOp(request)).await?;
        self.delegate_says(delegate.key(), |said| {
            said.into_iter().find_map(|said| match said {
                OutboundDelegateMsg::ApplicationMessage(message) => Some(message.payload),
                _ => None,
            })
        })
        .await
    }

    async fn delegate_says<T>(
        &mut self,
        from: &DelegateKey,
        wanted: impl Fn(Vec<OutboundDelegateMsg>) -> Option<T>,
    ) -> Result<Option<T>, String> {
        in_time(async {
            loop {
                match self.next().await {
                    Ok(HostResponse::DelegateResponse { key, values }) if key == *from => {
                        if let Some(found) = wanted(values) {
                            return Ok(Some(found));
                        }
                    }
                    Ok(_) => {}
                    Err(e) => match e.kind() {
                        ErrorKind::RequestError(RequestError::DelegateError(
                            NoDelegate::Missing(_),
                        )) => return Ok(None),
                        _ => return Err(e.to_string()),
                    },
                }
            }
        })
        .await
    }

    /// Asks for the contents of a box.
    pub async fn ask(&mut self, address: &ContractInstanceId) -> Result<(), String> {
        self.get(address, false).await
    }

    /// Asks for the contents of a box, now and each time they change. While this connection
    /// lasts, the node keeps the box, unless its disk is full of others that are followed too. It
    /// allows 500 of them for each connection.
    pub async fn follow(&mut self, address: &ContractInstanceId) -> Result<(), String> {
        self.get(address, true).await
    }

    pub async fn unfollow(&mut self, address: &ContractInstanceId) -> Result<(), String> {
        self.send(ContractRequest::Unsubscribe { key: *address })
            .await
    }

    async fn get(&mut self, address: &ContractInstanceId, subscribe: bool) -> Result<(), String> {
        self.send(ContractRequest::Get {
            key: *address,
            return_contract_code: false,
            subscribe,
            blocking_subscribe: false,
        })
        .await
    }

    /// The next box that arrives, and whether that is because it changed. `None` if Freenet cannot find it,
    /// or if it is empty.
    pub async fn answer(&mut self) -> Result<(ContractInstanceId, Option<Vec<u8>>, bool), String> {
        let (from, found, changed) = self.found().await?;
        Ok((from, found.map(|(_, contents)| contents), changed))
    }

    /// As `answer`, with the program of the box.
    async fn found(&mut self) -> Result<(ContractInstanceId, Option<Found>, bool), String> {
        loop {
            let answer = match self.next().await {
                Ok(HostResponse::ContractResponse(answer)) => answer,
                Ok(_) => continue,
                Err(e) => match e.kind() {
                    ErrorKind::RequestError(RequestError::ContractError(ContractError::Get {
                        key,
                        ..
                    })) => return Ok((*key.id(), None, false)),
                    _ => return Err(e.to_string()),
                },
            };
            match answer {
                ContractResponse::GetResponse { key, state, .. } => {
                    return Ok((*key.id(), held(&key, state.to_vec()), false))
                }
                ContractResponse::UpdateNotification {
                    key,
                    update: UpdateData::State(state),
                } => return Ok((*key.id(), held(&key, state.into_bytes()), true)),
                ContractResponse::NotFound { instance_id } => {
                    return Ok((instance_id, None, false))
                }
                _ => {}
            }
        }
    }

    /// Reads one box. `None` if Freenet cannot find it.
    pub async fn read<T: DeserializeOwned>(
        &mut self,
        address: &ContractInstanceId,
    ) -> Result<Option<T>, String> {
        let mut found = self.read_all(&[*address]).await?;
        Ok(found.pop().flatten())
    }

    /// Reads different boxes, and returns them in the same order. `None` for each that Freenet
    /// cannot find.
    pub async fn read_all<T: DeserializeOwned>(
        &mut self,
        addresses: &[ContractInstanceId],
    ) -> Result<Vec<Option<T>>, String> {
        let all = self.contents(addresses).await?.into_iter();
        all.map(|held| held.map(|held| read(&held)).transpose())
            .collect()
    }

    /// As `read_all`, for boxes that are not ours.
    pub async fn contents(
        &mut self,
        addresses: &[ContractInstanceId],
    ) -> Result<Vec<Option<Vec<u8>>>, String> {
        let mut all = vec![];
        for part in addresses.chunks(OPEN) {
            for found in self.boxes(part, PATIENCE).await? {
                all.push(found.ok_or(LATE)?.map(|(_, contents)| contents));
            }
        }
        Ok(all)
    }

    /// Asks for different boxes at once, each with its program, and waits only so long. `None` for each
    /// that has not answered by then.
    pub(crate) async fn boxes(
        &mut self,
        addresses: &[ContractInstanceId],
        patience: Duration,
    ) -> Result<Vec<Option<Option<Found>>>, String> {
        for address in addresses {
            self.ask(address).await?;
        }
        let mut found = HashMap::new();
        let all = async {
            while found.len() < addresses.len() {
                let (from, contents, _) = self.found().await?;
                // Or a late answer to an earlier question.
                if addresses.contains(&from) {
                    found.insert(from, contents);
                }
            }
            Ok::<_, String>(())
        };
        within(patience, all).await.unwrap_or(Ok(()))?;
        Ok(addresses.iter().map(|a| found.remove(a)).collect())
    }
}

/// Anyone can make a box without contents. That is no more than a box that does not exist.
fn held(key: &ContractKey, contents: Vec<u8>) -> Option<Found> {
    (!contents.is_empty()).then_some((*key.code_hash(), contents))
}

const LATE: &str = "Freenet does not answer. Try again.";

async fn in_time<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let done = within(PATIENCE, work).await;
    done.unwrap_or_else(|| Err(LATE.into()))
}

/// `None` if it takes longer.
async fn within<T>(patience: Duration, work: impl Future<Output = T>) -> Option<T> {
    #[cfg(not(target_family = "wasm"))]
    let done = tokio::time::timeout(patience, work).await.ok();
    #[cfg(target_family = "wasm")]
    let done = {
        use futures::future::{select, Either};
        let late = gloo_timers::future::sleep(patience);
        match select(std::pin::pin!(work), late).await {
            Either::Left((done, _)) => Some(done),
            Either::Right(_) => None,
        }
    };
    done
}

/// Reads the contents of a box.
pub fn read<T: DeserializeOwned>(contents: &[u8]) -> Result<T, String> {
    ciborium::from_reader(contents).map_err(|e| format!("cannot read the contents of a box: {e}"))
}

/// `native` is the encoding that this library speaks.
fn url(server: &str) -> String {
    let server = server.replacen("http", "ws", 1);
    format!("{server}/v1/contract/command?encodingProtocol=native")
}
