use defmt::info;
use embassy_futures::select::{Either, select};
use sat_core::net::Endpoint;
use sat_csp::{RunnerBuilder, StackResources};
use sat_drivers::{csp::CspDatagramSocket, storage::open_queue};
use sat_subsystems::payload::{BeaconConfig, MAX_CLIENT_RECORD_SIZE, PayloadSystem};

use crate::{
    config::{
        flash::{CLIENT_QUEUE_END, CLIENT_QUEUE_START},
        network::{
            BEACON_PORT, CLIENT_DATA_PORT, MTU, RX_QUEUE_DEPTH, SATELLITE_ADDRESS, TX_QUEUE_DEPTH,
        },
        radio::SERVICE,
    },
    devices::{flash::Flash, radios::RadioSx1262},
    resources::channels::PayloadWorkerHandle,
};

#[embassy_executor::task]
pub(crate) async fn run(
    interface: RadioSx1262,
    handle: PayloadWorkerHandle<'static>,
    flash: Flash,
) {
    let resources = StackResources::<MTU, TX_QUEUE_DEPTH, 2, RX_QUEUE_DEPTH>::new();
    let mut builder = RunnerBuilder::new(SATELLITE_ADDRESS.get(), interface, &resources)
        .expect("Payload CSP stack configuration is valid");
    let beacon_socket =
        CspDatagramSocket::new(builder.bind(BEACON_PORT).expect("Payload beacon port"));
    let client_socket = CspDatagramSocket::new(
        builder
            .bind(CLIENT_DATA_PORT)
            .expect("Payload client data port"),
    );
    let mut runner = builder.build();

    let queue =
        open_queue::<_, MAX_CLIENT_RECORD_SIZE>(flash, CLIENT_QUEUE_START..CLIENT_QUEUE_END)
            .expect("W25Q64 client queue partition is invalid");
    let config = BeaconConfig::new(SATELLITE_ADDRESS, Endpoint::broadcast(BEACON_PORT));
    let mut payload = PayloadSystem::new(
        beacon_socket,
        client_socket,
        queue,
        handle.event_tx,
        handle.cmd_rx,
        config,
    );
    info!(
        "[SAT::PAYLOAD] {} Hz: beacon every {} s on CSP port {}, client data on port {}",
        SERVICE.frequency_hz,
        config.interval_seconds.get(),
        BEACON_PORT,
        CLIENT_DATA_PORT
    );
    info!(
        "[SAT::PAYLOAD] W25Q queue range 0x{:08x}..0x{:08x}",
        CLIENT_QUEUE_START, CLIENT_QUEUE_END
    );

    let Either::First(result) = select(runner.run(), payload.run()).await;
    result.expect("Payload CSP runner failed");
    panic!("Payload CSP runner stopped");
}
