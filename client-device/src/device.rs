use core::sync::atomic::Ordering;

use defmt::{info, warn};
use embassy_time::Timer;
use sat_core::{net::Address, protocol::Beacon};
use sat_csp::{CspInterface, DEFAULT_MTU, Flags, HEADER_SIZE, Header, Packet, Priority};

use crate::{identity, led::BLINK_FLAG, tm::Telemetry};

const BEACON_PORT: u8 = 10;
const CLIENT_DATA_PORT: u8 = 11;
const SLOT_MS: u32 = 100;
const BEACON_GUARD_MS: u32 = 2000;

pub struct Device<R> {
    radio: R,
    address: Address,
    uid: u32,
}

impl<R> Device<R>
where
    R: CspInterface,
    R::Error: defmt::Format,
{
    pub fn new(radio: R, address: Address, uid: u32) -> Self {
        Self {
            radio,
            address,
            uid,
        }
    }

    pub async fn run(&mut self) -> ! {
        let mut frame = [0; DEFAULT_MTU];
        let mut beacon_count = 0_u32;

        loop {
            info!("Waiting for beacon...");
            let beacon = self.wait_beacon(&mut frame).await;
            beacon_count = beacon_count.wrapping_add(1);

            info!(
                "Beacon #{}: sat={} interval={}s ts={}",
                beacon_count,
                beacon.sat_addr.get(),
                beacon.interval_sec,
                beacon.timestamp
            );

            let interval_ms = u32::from(beacon.interval_sec) * 1000;
            let usable_ms = interval_ms.saturating_sub(BEACON_GUARD_MS);
            let num_slots = usable_ms / SLOT_MS;
            let delay_ms = if num_slots > 0 {
                (identity::rand_u32() % num_slots) * SLOT_MS
            } else {
                0
            };

            info!(
                "ALOHA slot = {}/{} delay = {} ms",
                delay_ms / SLOT_MS,
                num_slots,
                delay_ms
            );
            Timer::after_millis(u64::from(delay_ms)).await;

            BLINK_FLAG.store(true, Ordering::Relaxed);
            info!("TX slot fired at delay={}ms", delay_ms);

            let tm = Telemetry {
                node_addr: self.uid,
                sample_id: beacon_count,
                beacon_timestamp: beacon.timestamp,
                temp: 20.0 + (identity::rand_u32() % 150) as f32 / 10.0,
                bat_voltage: 3.3 + (identity::rand_u32() % 7) as f32 / 10.0,
            };
            self.send_client_telemetry(beacon.sat_addr, &tm, &mut frame)
                .await;
        }
    }

    async fn wait_beacon(&mut self, frame: &mut [u8; DEFAULT_MTU]) -> Beacon {
        loop {
            match self.radio.receive(frame).await {
                Ok(length) => {
                    if let Some(beacon) = frame
                        .get(..length)
                        .and_then(|bytes| decode_beacon(self.address, bytes))
                    {
                        return beacon;
                    }
                }
                Err(error) => warn!("Beacon RX failed: {:?}", error),
            }
            Timer::after_millis(100).await;
        }
    }

    async fn send_client_telemetry(
        &mut self,
        dest: Address,
        tm: &Telemetry,
        frame: &mut [u8; DEFAULT_MTU],
    ) {
        let Ok(length) = encode_telemetry(self.address, dest, tm, frame) else {
            warn!("Could not encode CSP telemetry");
            return;
        };
        info!("TX telemetry to {}: {:?}", dest.get(), tm);
        match self.radio.send(&frame[..length]).await {
            Ok(()) => info!("Radio TX done"),
            Err(error) => warn!("Telemetry TX failed: {:?}", error),
        }
    }
}

fn decode_beacon(address: Address, frame: &[u8]) -> Option<Beacon> {
    let packet = Packet::<DEFAULT_MTU>::decode(frame).ok()?;
    let header = packet.header();
    if header.flags() != Flags::NONE
        || header.destination_port() != BEACON_PORT
        || header.source_port() != BEACON_PORT
        || (header.destination() != Address::BROADCAST.get()
            && header.destination() != address.get())
    {
        return None;
    }

    let beacon = Beacon::decode(packet.payload()).ok()?;
    let source = Address::new_unicast(header.source())?;
    (beacon.sat_addr == source).then_some(beacon)
}

fn encode_telemetry(
    source: Address,
    destination: Address,
    tm: &Telemetry,
    frame: &mut [u8; DEFAULT_MTU],
) -> Result<usize, ()> {
    let header = Header::new(
        Priority::Normal,
        source.get(),
        destination.get(),
        CLIENT_DATA_PORT,
        CLIENT_DATA_PORT,
        Flags::NONE,
    )
    .map_err(|_| ())?;
    let (header_buffer, payload_buffer) = frame.split_at_mut(HEADER_SIZE);
    header.encode(header_buffer).map_err(|_| ())?;
    let payload = postcard::to_slice(tm, payload_buffer).map_err(|_| ())?;
    Ok(HEADER_SIZE + payload.len())
}
