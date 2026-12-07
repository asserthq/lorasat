mod defmt_stub;
mod phy_serial;

use std::{io, time::Duration};

use log::{info, warn};
use phy_serial::PhySerial;
use sat_core::{
    net::Address,
    protocol::{Beacon, GroundCommand, GroundCommandResponse},
};
use sat_csp::{
    CspInterface, DEFAULT_MTU, Flags, Packet, RdpClient, RdpConfig, RdpResources, RunnerBuilder,
    StackResources,
};

const MTU: usize = DEFAULT_MTU;
const COMMAND_PORT: u8 = 20;
const BEACON_PORT: u8 = 10;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(12);
type HostResources = StackResources<MTU, 4, 0, 4>;

struct Args {
    port: String,
    gs_addr: Address,
    sat_addr: Address,
    sniff: bool,
}

const USAGE: &str = "usage: gs-host <PORT> [--addr N] [--sat N] [--sniff]\n\
                     PORT     COM-порт T-Beam (COM5 или /dev/ttyUSB0)\n\
                     --addr   адрес станции (по умолчанию 2)\n\
                     --sat    адрес спутника (по умолчанию 1)\n\
                     --sniff  печатать принятые кадры CSP v2";

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut args = Args {
        port: String::new(),
        gs_addr: Address::new_unicast(2).unwrap(),
        sat_addr: Address::new_unicast(1).unwrap(),
        sniff: false,
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--addr" => args.gs_addr = parse_address(it.next())?,
            "--sat" => args.sat_addr = parse_address(it.next())?,
            "--sniff" => args.sniff = true,
            p if args.port.is_empty() && !p.starts_with('-') => args.port = p.into(),
            other => return Err(format!("неизвестный аргумент: {other}\n\n{USAGE}")),
        }
    }
    if args.port.is_empty() {
        return Err(USAGE.into());
    }
    if args.gs_addr == args.sat_addr && !args.sniff {
        return Err("Адреса НС и спутника должны различаться".into());
    }
    Ok(args)
}

fn parse_address(value: Option<String>) -> Result<Address, String> {
    let text = value.ok_or("после флага ожидается адрес CSP")?;
    let parsed = match text.strip_prefix("0x") {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => text.parse(),
    };
    parsed
        .ok()
        .and_then(Address::new_unicast)
        .ok_or_else(|| format!("недопустимый адрес CSP: {text}"))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    if std::env::args()
        .skip(1)
        .any(|arg| arg == "--help" || arg == "-h")
    {
        println!("{USAGE}");
        return Ok(());
    }
    let args = parse_args().map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    info!("Открываю {} ...", args.port);
    let serial = PhySerial::new(&args.port).await?;
    if args.sniff {
        sniff(serial).await
    } else {
        ground_station(serial, args.gs_addr, args.sat_addr).await
    }
}

async fn sniff(mut interface: impl CspInterface<Error = io::Error>) -> io::Result<()> {
    info!("Режим анализатора CSP v2 (Ctrl+C — выход)");
    let mut buffer = [0; MTU];
    loop {
        let length = interface.receive(&mut buffer).await?;
        let frame = &buffer[..length];
        let Ok(packet) = Packet::<MTU>::decode(frame) else {
            info!("RAW {length} байт: {frame:02x?}");
            continue;
        };
        let header = packet.header();
        if header.flags() == Flags::NONE
            && header.source_port() == BEACON_PORT
            && header.destination_port() == BEACON_PORT
            && let Ok(beacon) = Beacon::decode(packet.payload())
        {
            info!(
                "BEACON sat={} interval={}s timestamp={}",
                beacon.sat_addr.get(),
                beacon.interval_sec,
                beacon.timestamp
            );
        } else {
            info!(
                "CSP {}:{} -> {}:{} {:?} payload={:02x?}",
                header.source(),
                header.source_port(),
                header.destination(),
                header.destination_port(),
                header.flags(),
                packet.payload()
            );
        }
    }
}

async fn ground_station(
    interface: impl CspInterface<Error = io::Error>,
    gs_addr: Address,
    sat_addr: Address,
) -> io::Result<()> {
    let resources = HostResources::new();
    let rdp = RdpResources::new();
    let mut builder =
        RunnerBuilder::new(gs_addr.get(), interface, &resources).map_err(debug_error)?;
    let client = builder
        .rdp_client(&rdp, RdpConfig::new(0x1000))
        .map_err(debug_error)?;
    let mut runner = builder.build();
    tokio::select! {
        result = runner.run() => result.map_err(debug_error),
        result = console(client, gs_addr, sat_addr) => result,
        _ = rdp_clock(&rdp) => unreachable!("RDP clock stopped"),
    }
}

async fn rdp_clock(resources: &RdpResources<MTU>) -> ! {
    let start = tokio::time::Instant::now();
    let mut ticker = tokio::time::interval(Duration::from_millis(10));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticker.tick().await;
        resources.update_time(start.elapsed().as_millis() as u32);
    }
}

async fn console(
    client: RdpClient<'_, MTU>,
    gs_addr: Address,
    sat_addr: Address,
) -> io::Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in io::stdin().lines() {
            match line {
                Ok(line) if !tx.is_closed() => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                _ => break,
            }
        }
    });

    info!(
        "НС {}, спутник {}:{}; команды: ping, help, quit",
        gs_addr.get(),
        sat_addr.get(),
        COMMAND_PORT
    );
    let mut client = Some(client);
    let mut connection = None;
    while let Some(line) = rx.recv().await {
        match line.trim() {
            "ping" => {
                if let Some(client) = client.take() {
                    info!("Открываю RDP-сессию к {}:{}", sat_addr.get(), COMMAND_PORT);
                    connection = Some(
                        client
                            .connect(sat_addr.get(), COMMAND_PORT)
                            .await
                            .map_err(|error| io::Error::other(format!("RDP connect: {error}")))?,
                    );
                }
                let response = ping(connection.as_mut().expect("RDP session open")).await?;
                info!("Ping: {response:?}");
            }
            "help" => info!("Команды: ping, help, quit"),
            "quit" | "exit" => break,
            "" => {}
            other => warn!("Неизвестная команда: {other}"),
        }
    }
    Ok(())
}

async fn ping(
    connection: &mut sat_csp::RdpConnection<'_, MTU>,
) -> io::Result<GroundCommandResponse> {
    let mut buffer = [0; 8];
    let request = GroundCommand::Ping
        .encode(&mut buffer)
        .map_err(debug_error)?;
    connection
        .send(request)
        .await
        .map_err(|error| io::Error::other(format!("RDP send: {error}")))?;
    let response = tokio::time::timeout(RESPONSE_TIMEOUT, connection.recv())
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "satellite did not answer Ping"))?;
    GroundCommandResponse::decode(response.payload())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
}

fn debug_error(error: impl std::fmt::Debug) -> io::Error {
    io::Error::other(format!("{error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ping_roundtrip_over_cobs() {
        let (host_stream, sat_stream) = tokio::io::duplex(128);
        let host_resources = HostResources::new();
        let sat_resources = HostResources::new();
        let host_rdp = RdpResources::new();
        let sat_rdp = RdpResources::new();
        let mut host_builder =
            RunnerBuilder::new(2, PhySerial::from_stream(host_stream), &host_resources).unwrap();
        let client = host_builder
            .rdp_client(&host_rdp, RdpConfig::new(0x1000))
            .unwrap();
        let mut host_runner = host_builder.build();
        let mut sat_builder =
            RunnerBuilder::new(1, PhySerial::from_stream(sat_stream), &sat_resources).unwrap();
        let mut listener = sat_builder
            .listen_rdp(COMMAND_PORT, &sat_rdp, RdpConfig::new(0x2000))
            .unwrap();
        let mut sat_runner = sat_builder.build();

        let exchange = async {
            tokio::join!(
                async {
                    let mut connection = client.connect(1, COMMAND_PORT).await.unwrap();
                    for _ in 0..2 {
                        assert_eq!(
                            ping(&mut connection).await.unwrap(),
                            GroundCommandResponse::Received
                        );
                    }
                },
                async {
                    let mut connection = listener.accept().await.unwrap();
                    for _ in 0..2 {
                        let request = connection.recv().await;
                        assert_eq!(
                            GroundCommand::decode(request.payload()).unwrap(),
                            GroundCommand::Ping
                        );
                        let mut buffer = [0; 8];
                        let response = GroundCommandResponse::Received.encode(&mut buffer).unwrap();
                        connection.send(response).await.unwrap();
                    }
                }
            );
        };
        tokio::time::timeout(Duration::from_secs(2), async {
            tokio::select! {
                result = host_runner.run() => panic!("host runner stopped: {result:?}"),
                result = sat_runner.run() => panic!("sat runner stopped: {result:?}"),
                _ = rdp_clock(&host_rdp) => unreachable!(),
                _ = rdp_clock(&sat_rdp) => unreachable!(),
                () = exchange => {},
            }
        })
        .await
        .expect("CSP/RDP exchange timed out");
    }
}
