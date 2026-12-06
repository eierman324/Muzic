//! A small Tokio runtime for networking, servers and tunnels. The UI runs on
//! GPUI's own executor and only awaits the results.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use futures::future::BoxFuture;
use http_client::http::HeaderValue;
use http_client::{AsyncBody, HttpClient, Request, Response, Url};
use tokio::runtime::Runtime;

pub fn rt() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("muzic-net")
            .enable_all()
            .build()
            .expect("Tokio runtime")
    })
}

/// Runs `fut` on the Tokio runtime and returns the result – awaitable from GPUI too.
pub async fn run<T: Send + 'static>(fut: impl Future<Output = T> + Send + 'static) -> T {
    rt().spawn(fut).await.expect("background task aborted")
}

/// HTTP client for GPUI (cover images), via reqwest on the Tokio runtime.
pub struct Http {
    client: reqwest::Client,
}

impl Http {
    pub fn new() -> Arc<Http> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("Muzic-Desktop/", env!("CARGO_PKG_VERSION")))
            .pool_idle_timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("HTTP client");
        Arc::new(Http { client })
    }
}

impl HttpClient for Http {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let client = self.client.clone();
        let url = req.uri().to_string();
        let task = rt().spawn(async move {
            let r = client.get(url).send().await?;
            let status = r.status().as_u16();
            let bytes = r.bytes().await?;
            Ok::<_, reqwest::Error>((status, bytes.to_vec()))
        });
        Box::pin(async move {
            let (status, body) = task.await??;
            Ok(Response::builder()
                .status(status)
                .body(AsyncBody::from(body))?)
        })
    }
}
