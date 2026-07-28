use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::Client;
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::credentials::Credentials;
use crate::model::{Record, RecordType};
use crate::{AppError, USER_AGENT};

#[derive(Clone)]
pub struct BegetClient {
    http: Client,
    base_url: String,
    credentials: Credentials,
}

#[derive(Debug, Deserialize)]
struct Envelope {
    status: String,
    answer: Option<Answer>,
    error_text: Option<String>,
    error_code: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Answer {
    status: String,
    result: Option<Value>,
    error_text: Option<String>,
    error_code: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Domain {
    pub id: String,
    pub fqdn: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Subdomain {
    pub id: String,
    pub fqdn: String,
    pub domain_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DnsData {
    pub fqdn: String,
    pub records: BTreeMap<String, Vec<ApiRecord>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApiRecord {
    pub value: Option<String>,
    #[serde(deserialize_with = "deserialize_priority")]
    pub priority: u16,
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use secrecy::SecretString;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    fn credentials() -> Credentials {
        Credentials {
            login: "test-user".into(),
            password: SecretString::from("test-password"),
        }
    }

    #[tokio::test]
    async fn parses_nested_success_response() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/domain/getList"))
            .and(query_param("login", "test-user"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "status": "success",
                "answer": {
                    "status": "success",
                    "result": [{ "id": "1", "fqdn": "example.com" }]
                }
            })))
            .mount(&server)
            .await;
        let client = BegetClient::with_base_url(credentials(), server.uri()).unwrap();
        let domains = client.domains().await.unwrap();
        assert_eq!(domains[0].fqdn, "example.com");
    }

    #[tokio::test]
    async fn maps_authentication_errors() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "status": "error",
                "error_code": "AUTH_ERROR",
                "error_text": "denied"
            })))
            .mount(&server)
            .await;
        let client = BegetClient::with_base_url(credentials(), server.uri()).unwrap();
        assert!(matches!(
            client.domains().await,
            Err(AppError::Authentication(_))
        ));
    }
}

fn deserialize_priority<'de, D>(deserializer: D) -> Result<u16, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    match value {
        Value::String(s) => s.parse().map_err(serde::de::Error::custom),
        Value::Number(n) => n
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| serde::de::Error::custom("invalid priority")),
        _ => Err(serde::de::Error::custom("invalid priority")),
    }
}

impl BegetClient {
    #[must_use]
    pub fn account(&self) -> &str {
        &self.credentials.login
    }

    pub fn new(credentials: Credentials) -> Result<Self, AppError> {
        Self::with_base_url(credentials, "https://api.beget.com/api")
    }

    pub fn with_base_url(
        credentials: Credentials,
        base_url: impl Into<String>,
    ) -> Result<Self, AppError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| AppError::Internal(e.into()))?;
        Ok(Self {
            http,
            base_url: base_url.into(),
            credentials,
        })
    }

    async fn call<T: DeserializeOwned>(
        &self,
        section: &str,
        method: &str,
        input: Option<Value>,
    ) -> Result<T, AppError> {
        let mut query = vec![
            ("login", self.credentials.login.clone()),
            (
                "passwd",
                self.credentials.password.expose_secret().to_owned(),
            ),
            ("output_format", "json".to_owned()),
        ];
        if let Some(input) = input {
            query.push(("input_format", "json".to_owned()));
            query.push(("input_data", input.to_string()));
        }
        let response = self
            .http
            .get(format!("{}/{section}/{method}", self.base_url))
            .query(&query)
            .send()
            .await
            .map_err(|_| AppError::Network("request to Beget API failed".into()))?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|_| AppError::Network("failed to read Beget API response".into()))?;
        if !status.is_success() {
            return Err(AppError::Network(format!("HTTP {status}")));
        }
        let envelope: Envelope = serde_json::from_slice(&bytes).map_err(|e| AppError::Api {
            code: "INVALID_RESPONSE".into(),
            message: e.to_string(),
        })?;
        if envelope.status != "success" {
            let code = envelope.error_code.unwrap_or_else(|| "UNKNOWN".into());
            let message = envelope
                .error_text
                .unwrap_or_else(|| "unknown API error".into());
            return if code == "AUTH_ERROR" {
                Err(AppError::Authentication(message))
            } else {
                Err(AppError::Api { code, message })
            };
        }
        let answer = envelope.answer.ok_or_else(|| AppError::Api {
            code: "INVALID_RESPONSE".into(),
            message: "missing answer".into(),
        })?;
        if answer.status != "success" {
            return Err(AppError::Api {
                code: answer.error_code.unwrap_or_else(|| "UNKNOWN".into()),
                message: answer
                    .error_text
                    .unwrap_or_else(|| "unknown method error".into()),
            });
        }
        serde_json::from_value(answer.result.unwrap_or(Value::Null)).map_err(|e| AppError::Api {
            code: "INVALID_RESPONSE".into(),
            message: e.to_string(),
        })
    }

    pub async fn domains(&self) -> Result<Vec<Domain>, AppError> {
        self.call("domain", "getList", None).await
    }

    pub async fn subdomains(&self) -> Result<Vec<Subdomain>, AppError> {
        self.call("domain", "getSubdomainList", None).await
    }

    pub async fn dns_data(&self, fqdn: &str) -> Result<DnsData, AppError> {
        self.call("dns", "getData", Some(serde_json::json!({ "fqdn": fqdn })))
            .await
    }

    pub async fn change_records(&self, fqdn: &str, records: &[Record]) -> Result<(), AppError> {
        let mut groups: BTreeMap<&str, Vec<ApiRecord>> = BTreeMap::new();
        for record in records {
            groups
                .entry(match record.record_type {
                    RecordType::A => "A",
                    RecordType::MX => "MX",
                    RecordType::TXT => "TXT",
                    RecordType::CNAME => "CNAME",
                    RecordType::NS => "NS",
                })
                .or_default()
                .push(ApiRecord {
                    value: Some(record.value.clone()),
                    priority: record.resolved_priority().unwrap_or(0),
                });
        }
        let _: bool = self
            .call(
                "dns",
                "changeRecords",
                Some(serde_json::json!({ "fqdn": fqdn, "records": groups })),
            )
            .await?;
        Ok(())
    }

    pub async fn add_subdomain(&self, label: &str, domain_id: &str) -> Result<String, AppError> {
        self.call(
            "domain",
            "addSubdomainVirtual",
            Some(serde_json::json!({ "subdomain": label, "domain_id": domain_id })),
        )
        .await
    }

    pub async fn delete_subdomain(&self, id: &str) -> Result<(), AppError> {
        let _: bool = self
            .call(
                "domain",
                "deleteSubdomain",
                Some(serde_json::json!({ "id": id })),
            )
            .await?;
        Ok(())
    }
}
