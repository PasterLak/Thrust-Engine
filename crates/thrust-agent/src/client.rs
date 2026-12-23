use crate::endpoint::Endpoint;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;
use thrust_core::{Error, Result};

const CONNECT_TIME: Duration = Duration::from_secs(2);
const GREETING_TIME: Duration = Duration::from_secs(5);
const ANSWER_TIME: Duration = Duration::from_secs(120);

pub struct Client {
    reader: BufReader<TcpStream>,
    pub endpoint: Endpoint,
}

impl Client {
    pub fn connect(file: &Path) -> Result<Self> {
        let endpoint = Endpoint::read(file)?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
        let failed = || Error::wrap("agent.connect", "the project does not answer");
        let stream = TcpStream::connect_timeout(&address, CONNECT_TIME).map_err(failed())?;
        stream.set_nodelay(true).map_err(failed())?;
        stream.set_read_timeout(Some(GREETING_TIME)).map_err(failed())?;
        let mut client = Self {
            reader: BufReader::new(stream),
            endpoint,
        };
        let greeting = client.endpoint.token.clone();
        client.exchange(&greeting).map_err(|error| {
            Error::new(
                error.code,
                "the project did not accept the connection, it serves one client at a time",
            )
        })?;
        client
            .reader
            .get_ref()
            .set_read_timeout(Some(ANSWER_TIME))
            .map_err(failed())?;
        Ok(client)
    }

    fn exchange(&mut self, line: &str) -> Result<Value> {
        let failed = || Error::wrap("agent.connection", "the project stopped answering");
        let stream = self.reader.get_mut();
        stream
            .write_all(format!("{line}\n").as_bytes())
            .map_err(failed())?;
        let mut answer = String::new();
        let read = self.reader.read_line(&mut answer).map_err(failed())?;
        if read == 0 {
            return Err(Error::new(
                "agent.connection",
                "the project closed the connection",
            ));
        }
        serde_json::from_str(&answer).map_err(Error::wrap("agent.connection", "unreadable answer"))
    }

    pub fn request(&mut self, request: &Value) -> Result<Value> {
        self.exchange(&request.to_string())
    }
}
