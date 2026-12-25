//! The connection to a Freenet node.

use freenet_stdlib::client_api::{
    ClientError, ClientRequest, ContractRequest, ContractResponse, HostResponse, WebApi,
};
use freenet_stdlib::prelude::ContractInstanceId;
use serde::de::DeserializeOwned;

type Answer = Result<HostResponse, ClientError>;

pub struct Node {
    api: WebApi,
    #[cfg(target_family = "wasm")]
    answers: futures::channel::mpsc::UnboundedReceiver<Answer>,
}

impl Node {
    /// `host` is a name or address with a port.
    #[cfg(not(target_family = "wasm"))]
    pub async fn connect(host: &str) -> Result<Self, String> {
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(None)
            .max_frame_size(None);
        let (socket, _) =
            tokio_tungstenite::connect_async_with_config(url(host), Some(config), false)
                .await
                .map_err(|e| format!("cannot reach the Freenet node: {e}"))?;
        Ok(Self {
            api: WebApi::start(socket),
        })
    }

    /// `host` is a name or address with a port.
    #[cfg(target_family = "wasm")]
    pub async fn connect(host: &str) -> Result<Self, String> {
        use futures::{channel::mpsc, StreamExt};
        let socket = web_sys::WebSocket::new(&url(host))
            .map_err(|e| format!("cannot reach the Freenet node: {e:?}"))?;
        let (answer, answers) = mpsc::unbounded();
        let (opened, mut open) = mpsc::unbounded::<Result<(), String>>();
        let (failed, broken) = (opened.clone(), answer.clone());
        let api = WebApi::start(
            socket.clone(),
            move |result| drop(answer.unbounded_send(result)),
            move |e| {
                let _ = failed.unbounded_send(Err(e.to_string()));
                let _ = broken.unbounded_send(Err(e.to_string().into()));
            },
            move || drop(opened.unbounded_send(Ok(()))),
        );
        // The library's handler fails on the errors that browsers send. A close follows each.
        socket.set_onerror(None);
        open.next().await.unwrap_or(Err("no answer".into()))?;
        Ok(Self { api, answers })
    }

    pub async fn send(&mut self, request: ContractRequest<'static>) -> Result<(), String> {
        self.api
            .send(ClientRequest::ContractOp(request))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn receive(&mut self) -> Result<HostResponse, String> {
        #[cfg(not(target_family = "wasm"))]
        let answer: Answer = self.api.recv().await;
        #[cfg(target_family = "wasm")]
        let answer: Answer = {
            use futures::StreamExt;
            let closed = || Err("the connection is closed".to_string().into());
            self.answers.next().await.unwrap_or_else(closed)
        };
        answer.map_err(|e| e.to_string())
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
            let HostResponse::ContractResponse(answer) = self.receive().await? else {
                continue;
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
        loop {
            let (from, contents) = self.answer().await?;
            if from == *address {
                return contents.map(|contents| read(&contents)).transpose();
            }
        }
    }
}

/// Reads the contents of a box.
pub fn read<T: DeserializeOwned>(contents: &[u8]) -> Result<T, String> {
    ciborium::from_reader(contents).map_err(|e| format!("cannot read the contents of a box: {e}"))
}

/// `native` is the encoding that this library speaks.
fn url(host: &str) -> String {
    format!("ws://{host}/v1/contract/command?encodingProtocol=native")
}
