use std::io;
use std::time::Duration;

use sat_csp::{CspInterface, DEFAULT_MTU};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_serial::{SerialPort, SerialPortBuilderExt, SerialStream};

pub const BAUD_RATE: u32 = 115_200;

const MAX_ENCODED_LEN: usize = DEFAULT_MTU + DEFAULT_MTU / 254 + 1;

pub struct PhySerial<T> {
    port: T,
    rx: Vec<u8>,
    overflow: bool,
}

impl PhySerial<SerialStream> {
    pub async fn new(path: &str) -> io::Result<Self> {
        let port = tokio_serial::new(path, BAUD_RATE)
            .open_native_async()
            .map_err(io::Error::other)?;

        tokio::time::sleep(Duration::from_millis(2000)).await;
        port.clear(tokio_serial::ClearBuffer::Input)
            .map_err(io::Error::other)?;

        Ok(Self::from_stream(port))
    }
}

impl<T> PhySerial<T> {
    pub(crate) fn from_stream(port: T) -> Self {
        Self {
            port,
            rx: Vec::with_capacity(MAX_ENCODED_LEN),
            overflow: false,
        }
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin> CspInterface for PhySerial<T> {
    type Error = io::Error;

    async fn send(&mut self, payload: &[u8]) -> Result<(), Self::Error> {
        if payload.is_empty() || payload.len() > DEFAULT_MTU {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid LoRa frame size",
            ));
        }
        let mut frame = cobs_encode(payload);
        frame.push(0x00);
        self.port.write_all(&frame).await?;
        self.port.flush().await?;
        log::debug!("serial tx {} bytes", payload.len());
        Ok(())
    }

    async fn receive(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let mut byte = [0u8; 1];
        loop {
            match self.port.read(&mut byte).await {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
                Err(e) => return Err(e),
            }

            if byte[0] != 0 {
                if self.rx.len() == MAX_ENCODED_LEN {
                    self.overflow = true;
                } else {
                    self.rx.push(byte[0]);
                }
                continue;
            }

            if std::mem::take(&mut self.overflow) {
                self.rx.clear();
                log::warn!("serial: oversized frame discarded");
                continue;
            }
            if self.rx.is_empty() {
                continue;
            }
            let limit = buf.len().min(DEFAULT_MTU);
            let decoded = cobs_decode(&self.rx, &mut buf[..limit]);
            if !matches!(decoded, Some(n) if n > 0) {
                match std::str::from_utf8(&self.rx) {
                    Ok(text) if text.starts_with("gs-bridge:") => log::info!("{}", text.trim_end()),
                    _ => log::warn!("serial: invalid frame discarded"),
                }
            }
            self.rx.clear();
            if let Some(n) = decoded.filter(|&n| n > 0) {
                log::debug!("serial rx {} bytes", n);
                return Ok(n);
            }
        }
    }
}

pub fn cobs_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 254 + 2);
    let mut code_idx = 0;
    out.push(0);
    let mut code: u8 = 1;

    for &b in data {
        if b == 0 {
            out[code_idx] = code;
            code_idx = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(b);
            code += 1;
            if code == 0xFF {
                out[code_idx] = code;
                code_idx = out.len();
                out.push(0);
                code = 1;
            }
        }
    }
    out[code_idx] = code;
    out
}

pub fn cobs_decode(src: &[u8], dst: &mut [u8]) -> Option<usize> {
    let mut i = 0;
    let mut o = 0;
    while i < src.len() {
        let code = src[i] as usize;
        if code == 0 {
            return None;
        }
        i += 1;
        for _ in 1..code {
            if i >= src.len() || o >= dst.len() {
                return None;
            }
            dst[o] = src[i];
            o += 1;
            i += 1;
        }
        if code < 0xFF && i < src.len() {
            if o >= dst.len() {
                return None;
            }
            dst[o] = 0;
            o += 1;
        }
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(data: &[u8]) {
        let enc = cobs_encode(data);
        assert!(!enc.contains(&0), "в COBS не должно быть нулей");
        let mut dec = vec![0u8; data.len() + 8];
        let n = cobs_decode(&enc, &mut dec).unwrap();
        assert_eq!(&dec[..n], data);
    }

    #[tokio::test]
    async fn receive_keeps_partial_frame_after_cancellation() {
        use std::{
            future::{Future, poll_fn},
            pin::pin,
            task::Poll,
        };

        let (port, mut peer) = tokio::io::duplex(64);
        let mut serial = PhySerial::from_stream(port);
        let payload = [1, 0, 3];
        let frame = cobs_encode(&payload);
        let mut buffer = [0; DEFAULT_MTU];
        peer.write_all(&frame[..2]).await.unwrap();
        {
            let mut receive = pin!(serial.receive(&mut buffer));
            poll_fn(|cx| {
                assert!(receive.as_mut().poll(cx).is_pending());
                Poll::Ready(())
            })
            .await;
        }
        peer.write_all(&frame[2..]).await.unwrap();
        peer.write_all(&[0]).await.unwrap();
        let len = tokio::time::timeout(Duration::from_secs(1), serial.receive(&mut buffer))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buffer[..len], &payload);
    }

    #[tokio::test]
    async fn receive_resyncs_after_oversized_frame() {
        let (port, mut peer) = tokio::io::duplex(1024);
        let mut serial = PhySerial::from_stream(port);
        let mut frame = vec![1; MAX_ENCODED_LEN + 1];
        frame.extend([2, 42, 0, 2, 43, 0]);
        peer.write_all(&frame).await.unwrap();
        let mut buffer = [0; DEFAULT_MTU];
        let len = tokio::time::timeout(Duration::from_secs(1), serial.receive(&mut buffer))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buffer[..len], &[43]);
    }

    #[test]
    fn cobs_roundtrip() {
        roundtrip(b"");
        roundtrip(b"ping");
        roundtrip(&[0]);
        roundtrip(&[0, 0, 1, 0]);
        roundtrip(&[1, 2, 3, 0, 4, 5, 0]);
        let long: Vec<u8> = (0..600u32).map(|i| (i % 256) as u8).collect();
        roundtrip(&long);
        let no_zero: Vec<u8> = (0..300u32).map(|i| (i % 255 + 1) as u8).collect();
        roundtrip(&no_zero);
    }
}
