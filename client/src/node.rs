//! The connection to a Freenet node.

use freenet_stdlib::client_api::{
    ClientError, ClientRequest, ContractError, ContractRequest, ContractResponse, ErrorKind,
    HostResponse, RequestError, WebApi,
};
use freenet_stdlib::prelude::*;
use serde::de::DeserializeOwned;
use std::{future::Future, time::Duration};

type Answer = Result<HostResponse, ClientError>;

/// For one answer. A slow network needs long for a large file.
const PATIENCE: Duration = Duration::from_secs(120);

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
        self.api
            .send(ClientRequest::ContractOp(request))
            .await
            .map_err(|e| e.to_string())
    }

    async fn next(&mut self) -> Answer {
        #[cfg(not(target_family = "wasm"))]
        let answer: Answer = self.api.recv().await;
        #[cfg(target_family = "wasm")]
        let answer: Answer = {
            use futures::StreamExt;
            let closed = || Err("the connection is closed".to_string().into());
            self.answers.next().await.unwrap_or_else(closed)
        };
        answer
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

    /// Asks for the contents of a box.
    pub async fn ask(&mut self, address: &ContractInstanceId) -> Result<(), String> {
        self.send(ContractRequest::Get {
            key: *address,
            return_contract_code: false,
            subscribe: false,
            blocking_subscribe: false,
        })
        .await
    }

    /// The next box that arrives. `None` if Freenet cannot find it.
    pub async fn answer(&mut self) -> Result<(ContractInstanceId, Option<Vec<u8>>), String> {
        loop {
            let answer = match self.next().await {
                Ok(HostResponse::ContractResponse(answer)) => answer,
                Ok(_) => continue,
                Err(e) => match e.kind() {
                    ErrorKind::RequestError(RequestError::ContractError(ContractError::Get {
                        key,
                        ..
                    })) => return Ok((*key.id(), None)),
                    _ => return Err(e.to_string()),
                },
            };
            match answer {
                ContractResponse::GetResponse { key, state, .. } => {
                    return Ok((*key.id(), Some(state.to_vec())))
                }
                ContractResponse::NotFound { instance_id } => return Ok((instance_id, None)),
                _ => {}
            }
        }
    }

    /// Reads one box. `None` if Freenet cannot find it.
    pub async fn read<T: DeserializeOwned>(
        &mut self,
        address: &ContractInstanceId,
    ) -> Result<Option<T>, String> {
        self.ask(address).await?;
        in_time(async {
            loop {
                let (from, contents) = self.answer().await?;
                if from == *address {
                    return contents.map(|contents| read(&contents)).transpose();
                }
            }
        })
        .await
    }
}

async fn in_time<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    #[cfg(not(target_family = "wasm"))]
    let done = tokio::time::timeout(PATIENCE, work).await.ok();
    #[cfg(target_family = "wasm")]
    let done = {
        use futures::future::{select, Either};
        let late = gloo_timers::future::sleep(PATIENCE);
        match select(std::pin::pin!(work), late).await {
            Either::Left((done, _)) => Some(done),
            Either::Right(_) => None,
        }
    };
    done.unwrap_or_else(|| Err("Freenet does not answer. Try again.".into()))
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
