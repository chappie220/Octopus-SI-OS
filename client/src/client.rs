use std::{io::Read, time::Duration};

use octopus_protocol::{API, ApiError, Conversation, Overview, valid_token};
use reqwest::{
    Url,
    blocking::{Client, RequestBuilder},
};
use serde::{Serialize, de::DeserializeOwned};

#[derive(Clone)]
pub struct Session {
    origin: Url,
    client: Client,
    bearer: String,
}

impl Session {
    pub fn host(&self) -> Option<&str> {
        self.origin.host_str()
    }

    pub fn connect(origin: &str, token: &str) -> Result<Self, String> {
        let origin = Url::parse(origin.trim()).map_err(|_| "Enter the Octopus server address")?;
        let encrypted = origin.scheme() == "https";
        let loopback = origin.scheme() == "http" && origin.host_str() == Some("127.0.0.1");
        if !(encrypted || loopback)
            || origin.host().is_none()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
        {
            return Err("Use an HTTPS origin or a local tunnel at http://127.0.0.1".into());
        }
        if !valid_token(token) {
            return Err("Enter the 64-character connection token".into());
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(6))
            .build()
            .map_err(|_| "Could not initialize the connection")?;
        Ok(Self {
            client,
            origin,
            bearer: token.into(),
        })
    }

    pub fn overview(&self) -> Result<Overview, String> {
        self.request(self.client.get(self.url("/overview")))
    }

    pub fn get<T: DeserializeOwned>(&self, route: &str, refresh: bool) -> Result<T, String> {
        let mut url = self.url(route);
        if refresh {
            url.query_pairs_mut().append_pair("refresh", "true");
        }
        self.request(self.client.get(url))
    }

    pub fn task(&self, id: &str) -> Result<Conversation, String> {
        self.request(self.client.get(self.url(&format!("/tasks/{id}"))))
    }

    pub fn post<T: DeserializeOwned>(
        &self,
        route: &str,
        body: &impl Serialize,
    ) -> Result<T, String> {
        self.request(self.client.post(self.url(route)).json(body))
    }

    fn url(&self, route: &str) -> Url {
        let mut url = self.origin.clone();
        url.set_path(&format!("{API}{route}"));
        url
    }

    fn request<T: DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, String> {
        let response = req
            .bearer_auth(&self.bearer)
            .send()
            .map_err(|_| "Could not reach Octopus")?;
        let status = response.status();
        let mut bytes = Vec::new();
        const LIMIT: u64 = 8 * 1024 * 1024;
        response
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read the Octopus response")?;
        if bytes.len() as u64 > LIMIT {
            return Err("Octopus response is too large".into());
        }
        if !status.is_success() {
            return Err(serde_json::from_slice::<ApiError>(&bytes)
                .map(|error| error.error)
                .unwrap_or_else(|_| format!("Octopus returned HTTP {}", status.as_u16())));
        }
        serde_json::from_slice(&bytes).map_err(|_| "Octopus returned an invalid response".into())
    }
}
