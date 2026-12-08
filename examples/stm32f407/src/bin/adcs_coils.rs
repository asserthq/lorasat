#![no_std]
#![no_main]

use defmt::{info, warn};
use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_embedded_hal::shared_bus::asynch::i2c::I2cDevice;
use embassy_executor::Spawner;
use embassy_stm32::{
    Peri, bind_interrupts, dma,
    gpio::{Level, Output, OutputType, Speed},
    i2c::{self, I2c},
    peripherals,
    time::Hertz,
    timer::{
        low_level::CountingMode,
        simple_pwm::{PwmPin, SimplePwm, SimplePwmChannel},
    },
};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use embassy_time::{Duration, Timer, with_timeout};
use sat_core::adcs::{Imu, Mag, SunSensors};
use sat_drivers::{imu::ImuBmi088, mag::MagMmc5983, sun_sensors::SunSensorsVeml6030};

use stm32f407_lib as _;

const PWM_FREQUENCY: Hertz = Hertz(20_000);

const QUIET_TIME: Duration = Duration::from_millis(50);
const SENSOR_TIMEOUT: Duration = Duration::from_millis(250);
const PWM_TEST_TIME: Duration = Duration::from_millis(100);
const CYCLE_PAUSE: Duration = Duration::from_millis(500);
const TEST_DUTY_PERCENT: u8 = 5;

#[derive(Clone, Copy, defmt::Format)]
enum TestOutput {
    XPositive,
    XNegative,
    YPositive,
    YNegative,
    ZPositive,
    ZNegative,
}

const TEST_OUTPUTS: [TestOutput; 6] = [
    TestOutput::XPositive,
    TestOutput::XNegative,
    TestOutput::YPositive,
    TestOutput::YNegative,
    TestOutput::ZPositive,
    TestOutput::ZNegative,
];

pub(crate) type Tim3PwmChannel = SimplePwmChannel<'static, peripherals::TIM3>;
pub(crate) type Tim4PwmChannel = SimplePwmChannel<'static, peripherals::TIM4>;

pub(crate) struct CoilsParts {
    // X: PD14 = TIM4_CH3, PD15 = TIM4_CH4.
    pub x_in1: Tim4PwmChannel,
    pub x_in2: Tim4PwmChannel,
    // Y: PC6 = TIM3_CH1, PC7 = TIM3_CH2.
    pub y_in1: Tim3PwmChannel,
    pub y_in2: Tim3PwmChannel,
    // Z: PB1 = TIM3_CH4, PB0 = TIM3_CH3.
    pub z_in1: Tim3PwmChannel,
    pub z_in2: Tim3PwmChannel,
    pub sleep: Output<'static>,
}

impl CoilsParts {
    fn stop(&mut self) {
        self.sleep.set_low();
        self.x_in1.set_duty_cycle_fully_off();
        self.x_in2.set_duty_cycle_fully_off();
        self.y_in1.set_duty_cycle_fully_off();
        self.y_in2.set_duty_cycle_fully_off();
        self.z_in1.set_duty_cycle_fully_off();
        self.z_in2.set_duty_cycle_fully_off();
    }

    fn test_pwm(&mut self, output: TestOutput) -> PwmPhase<'_> {
        self.stop();
        let phase = PwmPhase { coils: self };
        // nSLEEP stays LOW. Only the MCU input waveform is exercised.
        match output {
            TestOutput::XPositive => phase.coils.x_in1.set_duty_cycle_percent(TEST_DUTY_PERCENT),
            TestOutput::XNegative => phase.coils.x_in2.set_duty_cycle_percent(TEST_DUTY_PERCENT),
            TestOutput::YPositive => phase.coils.y_in1.set_duty_cycle_percent(TEST_DUTY_PERCENT),
            TestOutput::YNegative => phase.coils.y_in2.set_duty_cycle_percent(TEST_DUTY_PERCENT),
            TestOutput::ZPositive => phase.coils.z_in1.set_duty_cycle_percent(TEST_DUTY_PERCENT),
            TestOutput::ZNegative => phase.coils.z_in2.set_duty_cycle_percent(TEST_DUTY_PERCENT),
        }
        phase
    }
}

struct PwmPhase<'a> {
    coils: &'a mut CoilsParts,
}

impl Drop for PwmPhase<'_> {
    fn drop(&mut self) {
        // Also clears PWM if the pulse future is cancelled and dropped.
        self.coils.stop();
    }
}

pub(crate) struct CoilsHardware {
    pub tim3: Peri<'static, peripherals::TIM3>,
    pub tim4: Peri<'static, peripherals::TIM4>,

    pub x_in1: Peri<'static, peripherals::PD14>,
    pub x_in2: Peri<'static, peripherals::PD15>,
    pub y_in1: Peri<'static, peripherals::PC6>,
    pub y_in2: Peri<'static, peripherals::PC7>,
    pub z_in1: Peri<'static, peripherals::PB1>,
    pub z_in2: Peri<'static, peripherals::PB0>,

    pub sleep: Peri<'static, peripherals::PC5>,
}

pub(crate) fn init(hw: CoilsHardware) -> CoilsParts {
    let CoilsHardware {
        tim3,
        tim4,
        x_in1,
        x_in2,
        y_in1,
        y_in2,
        z_in1,
        z_in2,
        sleep,
    } = hw;

    let sleep = Output::new(sleep, Level::Low, Speed::Low);

    let pwm_yz = SimplePwm::new(
        tim3,
        Some(PwmPin::new(y_in1, OutputType::PushPull)),
        Some(PwmPin::new(y_in2, OutputType::PushPull)),
        Some(PwmPin::new(z_in2, OutputType::PushPull)),
        Some(PwmPin::new(z_in1, OutputType::PushPull)),
        PWM_FREQUENCY,
        CountingMode::EdgeAlignedUp,
    );

    let pwm_x = SimplePwm::new(
        tim4,
        None,
        None,
        Some(PwmPin::new(x_in1, OutputType::PushPull)),
        Some(PwmPin::new(x_in2, OutputType::PushPull)),
        PWM_FREQUENCY,
        CountingMode::EdgeAlignedUp,
    );

    let mut yz = pwm_yz.split();
    let mut x = pwm_x.split();

    yz.ch1.set_duty_cycle_fully_off();
    yz.ch2.set_duty_cycle_fully_off();
    yz.ch3.set_duty_cycle_fully_off();
    yz.ch4.set_duty_cycle_fully_off();
    x.ch3.set_duty_cycle_fully_off();
    x.ch4.set_duty_cycle_fully_off();

    yz.ch1.enable();
    yz.ch2.enable();
    yz.ch3.enable();
    yz.ch4.enable();
    x.ch3.enable();
    x.ch4.enable();

    CoilsParts {
        x_in1: x.ch3,
        x_in2: x.ch4,
        y_in1: yz.ch1,
        y_in2: yz.ch2,
        z_in1: yz.ch4,
        z_in2: yz.ch3,
        sleep,
    }
}

bind_interrupts!(struct Irqs {
    I2C1_EV => i2c::EventInterruptHandler<peripherals::I2C1>;
    I2C1_ER => i2c::ErrorInterruptHandler<peripherals::I2C1>;
    DMA1_STREAM6 => dma::InterruptHandler<peripherals::DMA1_CH6>;
    DMA1_STREAM0 => dma::InterruptHandler<peripherals::DMA1_CH0>;
});

#[embassy_executor::main]
async fn main(_spawner: Spawner) -> ! {
    let p = embassy_stm32::init(Default::default());
    let mut coils = init(CoilsHardware {
        tim3: p.TIM3,
        tim4: p.TIM4,
        x_in1: p.PD14,
        x_in2: p.PD15,
        y_in1: p.PC6,
        y_in2: p.PC7,
        z_in1: p.PB1,
        z_in2: p.PB0,
        sleep: p.PC5,
    });

    let mut config = i2c::Config::default();
    config.scl_pullup = true;
    config.sda_pullup = true;

    let i2c1 = I2c::new(
        p.I2C1,     // Аппаратный контроллер I2C1.
        p.PB8,      // SCL — тактовая линия.
        p.PB9,      // SDA — линия данных.
        p.DMA1_CH6, // DMA для передачи.
        p.DMA1_CH0, // DMA для приёма.
        Irqs, config,
    );

    let i2c2 = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, config);

    let i2c3 = I2c::new_blocking(p.I2C3, p.PA8, p.PC9, config);

    let mut delay = embassy_time::Delay;
    let bus1 = Mutex::<NoopRawMutex, _>::new(i2c1);
    let bus2 = Mutex::<NoopRawMutex, _>::new(BlockingAsync::new(i2c2));
    let bus3 = Mutex::<NoopRawMutex, _>::new(BlockingAsync::new(i2c3));

    let mag_i2c = I2cDevice::new(&bus1);
    let acc_i2c = I2cDevice::new(&bus1);
    let gyro_i2c = I2cDevice::new(&bus1);

    let mut mag = MagMmc5983::new(mag_i2c, &mut delay)
        .await
        .expect("MMC5983MA initialization failed");

    let mut imu = ImuBmi088::new(acc_i2c, gyro_i2c, &mut delay)
        .await
        .expect("BMI088 initialization failed");

    let mut sun_sensors = SunSensorsVeml6030::new(
        I2cDevice::new(&bus1),
        I2cDevice::new(&bus1),
        I2cDevice::new(&bus2),
        I2cDevice::new(&bus2),
        I2cDevice::new(&bus3),
        I2cDevice::new(&bus3),
    );

    sun_sensors
        .init()
        .await
        .expect("Sun sensors initialization failed");

    info!("Dry-run only: coil bridges stay disabled, PWM signals are tested separately");
    let mut output_index = 0;

    loop {
        // 1. Quiet phase: no PWM; allow time before reading the magnetometer.
        coils.stop();
        Timer::after(QUIET_TIME).await;

        // 2. Measurement phase: read all sensors with the bridges disabled.
        let sensors_ready = read_sensors(&mut mag, &mut imu, &mut sun_sensors).await;

        // 3. PWM phase: no I2C reads or logging between start and stop.
        if sensors_ready {
            let output = TEST_OUTPUTS[output_index];
            info!("PWM {:?}: {}%, nSLEEP=LOW", output, TEST_DUTY_PERCENT);
            let phase = coils.test_pwm(output);
            Timer::after(PWM_TEST_TIME).await;
            drop(phase);
            output_index = (output_index + 1) % TEST_OUTPUTS.len();
        } else {
            warn!("PWM phase skipped: sensor error, timeout or invalid sample");
        }

        // 4. Rest phase: all PWM outputs are zero and nSLEEP remains LOW.
        Timer::after(CYCLE_PAUSE).await;
    }
}

async fn read_sensors<M, I, S>(mag: &mut M, imu: &mut I, sun_sensors: &mut S) -> bool
where
    M: Mag,
    I: Imu,
    S: SunSensors,
    M::Error: defmt::Format,
    I::Error: defmt::Format,
    S::Error: defmt::Format,
{
    let mut ready = true;

    match with_timeout(SENSOR_TIMEOUT, mag.read()).await {
        Ok(Ok(b)) => {
            info!("Mag [gauss]: x={} y={} z={}", b.x, b.y, b.z);
            ready &= b.iter().all(|value| value.is_finite());
        }
        Ok(Err(error)) => {
            warn!("MMC5983MA read failed: {:?}", error);
            ready = false;
        }
        Err(_) => {
            warn!("MMC5983MA read timed out");
            ready = false;
        }
    }

    match with_timeout(SENSOR_TIMEOUT, imu.read_sample()).await {
        Ok(Ok(sample)) => {
            let [x, y, z] = sample.angular_velocity_rad_s;
            info!("Gyro [rad/s]: x={} y={} z={}", x, y, z);
            let [x, y, z] = sample.acceleration_m_s2;
            info!("Acc [m/s2]: x={} y={} z={}", x, y, z);
            info!("Temperature [C]: {}", sample.temperature_c);
            ready &= sample
                .angular_velocity_rad_s
                .iter()
                .all(|value| value.is_finite())
                && sample
                    .acceleration_m_s2
                    .iter()
                    .all(|value| value.is_finite())
                && sample.temperature_c.is_finite();
        }
        Ok(Err(error)) => {
            warn!("BMI088 read failed: {:?}", error);
            ready = false;
        }
        Err(_) => {
            warn!("BMI088 read timed out");
            ready = false;
        }
    }

    // BlockingAsync does not make an in-progress I2C2/I2C3 transaction
    // preemptible. Its HAL timeout still determines the blocking bound.
    match with_timeout(SENSOR_TIMEOUT, sun_sensors.read()).await {
        Ok(Ok(illum)) => {
            info!(
                "Lux: +X={} -X={} +Y={} -Y={} +Z={} -Z={}",
                illum.x_pos, illum.x_neg, illum.y_pos, illum.y_neg, illum.z_pos, illum.z_neg,
            );
            ready &= [
                illum.x_pos,
                illum.x_neg,
                illum.y_pos,
                illum.y_neg,
                illum.z_pos,
                illum.z_neg,
            ]
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0);
        }
        Ok(Err(error)) => {
            warn!("Sun sensors read failed: {:?}", error);
            ready = false;
        }
        Err(_) => {
            warn!("Sun sensors read timed out");
            ready = false;
        }
    }

    ready
}
