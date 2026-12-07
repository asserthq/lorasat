use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Ticker};
use sat_core::{
    net::{DatagramSocket, Endpoint},
    protocol::Beacon,
};
use sat_csp::{RunnerBuilder, StackResources};
use sat_drivers::csp::CspDatagramSocket;
use sat_subsystems::payload::DEFAULT_BEACON_INTERVAL_SECONDS;

use crate::{
    config::{
        network::{BEACON_PORT, MTU, RX_QUEUE_DEPTH, SATELLITE_ADDRESS, TX_QUEUE_DEPTH},
        radio::SERVICE,
    },
    devices::radios::RadioSx1262,
};

#[embassy_executor::task]
pub(crate) async fn run(interface: RadioSx1262) {
    let resources = StackResources::<MTU, TX_QUEUE_DEPTH, 1, RX_QUEUE_DEPTH>::new();
    let mut builder = RunnerBuilder::new(SATELLITE_ADDRESS.get(), interface, &resources)
        .expect("Service CSP stack configuration is valid");
    let socket = CspDatagramSocket::new(builder.bind(BEACON_PORT).expect("Service beacon port"));
    let mut runner = builder.build();

    info!(
        "[SAT::SERVICE] {} Hz: beacon every {} s on CSP port {}",
        SERVICE.frequency_hz, DEFAULT_BEACON_INTERVAL_SECONDS, BEACON_PORT
    );
    let Either::First(result) = select(runner.run(), send_beacons(socket)).await;
    result.expect("Service CSP runner failed");
    panic!("Service CSP runner stopped");
}

async fn send_beacons(mut socket: impl DatagramSocket) -> ! {
    let interval_sec = DEFAULT_BEACON_INTERVAL_SECONDS;
    let mut ticker = Ticker::every(Duration::from_secs(u64::from(interval_sec)));
    let destination = Endpoint::broadcast(BEACON_PORT);
    let mut buffer = [0; MTU];

    loop {
        ticker.next().await;
        let beacon = Beacon {
            sat_addr: SATELLITE_ADDRESS,
            interval_sec,
            timestamp: Instant::now().as_millis(),
        };
        let payload = beacon
            .encode(&mut buffer)
            .expect("Service beacon fits the buffer");
        if socket.send_to(destination, payload).await.is_err() {
            warn!("[SAT::SERVICE] beacon enqueue failed");
        }
    }
}
