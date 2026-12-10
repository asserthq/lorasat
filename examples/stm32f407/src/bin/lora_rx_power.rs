#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::{
    Config, bind_interrupts, dma,
    exti::{self, ExtiInput},
    gpio::{Level, Output, Pull, Speed},
    interrupt, peripherals,
    rcc::Sysclk,
    spi::{self, Spi},
    time::khz,
};
use embassy_time::{Delay, Duration, Timer, with_timeout};
use embedded_hal_bus::spi::ExclusiveDevice;
use lora_phy::{
    iv::GenericSx126xInterfaceVariant,
    mod_params::{Bandwidth, CodingRate, RadioMode, SpreadingFactor},
    mod_traits::RadioKind,
    sx126x::{self, Sx126x, Sx1262, TcxoCtrlVoltage},
};
use stm32f407_lib as _;

const FREQUENCY_HZ: u32 = 868_000_000;
const TX_POWER_DBM: i32 = 33;
const BASELINE: Duration = Duration::from_secs(2);
const CW_WINDOW: Duration = Duration::from_secs(9);
const RADIO_TIMEOUT: Duration = Duration::from_secs(2);

bind_interrupts!(struct Irqs {
    DMA1_STREAM3 => dma::InterruptHandler<peripherals::DMA1_CH3>;
    DMA1_STREAM4 => dma::InterruptHandler<peripherals::DMA1_CH4>;
    EXTI4 => exti::InterruptHandler<interrupt::typelevel::EXTI4>;
    EXTI9_5 => exti::InterruptHandler<interrupt::typelevel::EXTI9_5>;
});

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut config = Config::default();
    config.rcc.hsi = true;
    config.rcc.sys = Sysclk::HSI;
    let p = embassy_stm32::init(config);

    let nss = Output::new(p.PB12, Level::High, Speed::Low);
    let reset = Output::new(p.PD3, Level::High, Speed::Low);
    let dio1 = ExtiInput::new(p.PD4, p.EXTI4, Pull::Up, Irqs);
    let busy = ExtiInput::new(p.PD5, p.EXTI5, Pull::Up, Irqs);
    let mut spi_config = spi::Config::default();
    spi_config.frequency = khz(200);
    let spi = Spi::new(
        p.SPI2, p.PB13, p.PB15, p.PB14, p.DMA1_CH4, p.DMA1_CH3, Irqs, spi_config,
    );
    let spi = ExclusiveDevice::new(spi, nss, Delay).expect("GPIO chip-select is infallible");
    let interface = GenericSx126xInterfaceVariant::new(reset, dio1, busy, None, None)
        .expect("SX1262 interface setup failed");
    let mut radio = Sx126x::new(
        spi,
        interface,
        sx126x::Config {
            chip: Sx1262,
            tcxo_ctrl: Some(TcxoCtrlVoltage::Ctrl1V8),
            use_dcdc: true,
            rx_boost: false,
        },
    );

    with_timeout(RADIO_TIMEOUT, async {
        radio.reset(&mut Delay).await?;
        radio.ensure_ready(RadioMode::Sleep).await?;
        radio.set_standby().await?;
        radio.init_lora(false).await?;
        radio.calibrate_image(FREQUENCY_HZ).await?;
        let modulation = radio.create_modulation_params(
            SpreadingFactor::_12,
            Bandwidth::_125KHz,
            CodingRate::_4_5,
            FREQUENCY_HZ,
        )?;
        radio.set_modulation_params(&modulation).await?;
        radio
            .set_tx_power_and_ramp_time(TX_POWER_DBM, Some(&modulation), true)
            .await?;
        radio.set_channel(FREQUENCY_HZ).await?;
        radio.set_irq_params(None).await
    })
    .await
    .expect("SX1262 setup timed out")
    .expect("SX1262 setup failed");

    info!(
        "{} Hz: 2 s standby, then 9 s CW TX at {} dBm; use a 50-ohm load",
        FREQUENCY_HZ, TX_POWER_DBM
    );
    Timer::after(BASELINE).await;

    if let Err(error) = measure_cw(&mut radio).await {
        let reset_ok = radio.reset(&mut Delay).await.is_ok();
        defmt::panic!("{}; SX1262 reset completed: {}", error, reset_ok);
    }
    info!("CW TX done; SX1262 in standby");
}

async fn measure_cw(radio: &mut impl RadioKind) -> Result<(), &'static str> {
    with_timeout(RADIO_TIMEOUT, radio.set_tx_continuous_wave_mode())
        .await
        .map_err(|_| "SX1262 CW start timed out")?
        .map_err(|_| "SX1262 CW start failed")?;
    Timer::after(CW_WINDOW).await;
    with_timeout(RADIO_TIMEOUT, radio.set_standby())
        .await
        .map_err(|_| "SX1262 standby timed out")?
        .map_err(|_| "SX1262 standby failed")
}
