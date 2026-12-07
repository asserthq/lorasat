use defmt::{info, warn};
use embassy_futures::select::select4;
use embassy_sync::channel::SendDynamicReceiver;
use embassy_time::{Duration, Instant, Timer};
use sat_csp::RdpResources;
use sat_drivers::storage::RamQueueStorage;
use sat_subsystems::{
    cdh::{CdhConfig, CdhSystem, ControllerHandles},
    payload::PayloadEvent,
};

use crate::{
    config::{
        cdh::BEACON_INTERVAL_SECS,
        network::{BEACON_PORT, COMMAND_PORT, MTU, SATELLITE_ADDRESS},
        radio::PLATFORM,
        storage::{DEPTH as STORAGE_DEPTH, ENTRY_SIZE as STORAGE_ENTRY_SIZE},
    },
    devices::radios::RadioSx1262,
    network::CspStack,
    resources::ProtocolStackResources,
};

#[embassy_executor::task]
pub(crate) async fn run(interface: RadioSx1262, handles: ControllerHandles<'static>) {
    let resources = ProtocolStackResources::new();
    let CspStack {
        beacon_socket,
        command_listener,
        mut runner,
    } = CspStack::bind(interface, &resources).expect("CSP stack configuration is valid");

    let payload_events = handles.service.event_rx;
    let mut cdh = CdhSystem::new(
        CdhConfig {
            beacon_interval: Duration::from_secs(u64::from(BEACON_INTERVAL_SECS)),
            satellite_address: SATELLITE_ADDRESS,
            beacon_port: BEACON_PORT,
        },
        handles,
        beacon_socket,
        command_listener,
        RamQueueStorage::<STORAGE_ENTRY_SIZE, STORAGE_DEPTH>::new(),
        RamQueueStorage::<STORAGE_ENTRY_SIZE, STORAGE_DEPTH>::new(),
    );

    info!(
        "[SAT::CDH] {} Hz: listening for RDP on CSP port {}",
        PLATFORM.frequency_hz, COMMAND_PORT
    );
    let _ = select4(
        runner.run(),
        cdh.run_without_beacons(),
        run_rdp_clock(&resources.rdp),
        log_payload_events(payload_events),
    )
    .await;

    panic!("CDH task stopped")
}

async fn log_payload_events(events: SendDynamicReceiver<'_, PayloadEvent>) -> ! {
    loop {
        match events.receive().await {
            PayloadEvent::ClientRecordStored {
                source,
                payload_length,
            } => info!(
                "[SAT::PAYLOAD] stored {} bytes from {}:{} in W25Q",
                payload_length,
                source.addr().get(),
                source.port()
            ),
            PayloadEvent::ClientRecordRejected {
                source,
                payload_length,
                reason,
            } => warn!(
                "[SAT::PAYLOAD] rejected {} bytes from {}:{}: {:?}",
                payload_length,
                source.addr().get(),
                source.port(),
                reason
            ),
            PayloadEvent::BeaconSendFailed { .. } => warn!("[SAT::PAYLOAD] beacon enqueue failed"),
            PayloadEvent::ClientReceiveFailed => warn!("[SAT::PAYLOAD] client receive failed"),
            PayloadEvent::BeaconSent { .. }
            | PayloadEvent::Pong
            | PayloadEvent::CommandCompleted(_)
            | PayloadEvent::State(_) => {}
        }
    }
}

async fn run_rdp_clock(resources: &RdpResources<MTU>) -> ! {
    loop {
        resources.update_time(Instant::now().as_millis() as u32);
        Timer::after_millis(10).await;
    }
}
