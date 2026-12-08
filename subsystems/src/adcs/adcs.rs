use crate::link::WorkerHandle;

// Подключаем тип ошибки подсистемы СОС.
use super::error::AdcsError;

// Duration нужен для задания интервала времени.
use core::time::Duration;
use defmt_or_log::info;

use embassy_time::Instant;
// Vector3 — вектор из трёх чисел типа f32.
// Здесь он используется для магнитного поля и управляющих сигналов катушек.
use nalgebra::Vector3;

// Импортируем интерфейсы и типы из ядра программы (core).
use sat_core::adcs::{
    AdcsCommand, AdcsEvent, AdcsMode, BdotAlgorithm, Coils, Imu, Mag, SunSensors,
};

// Импортируем общий интерфейс задержки.
use sat_core::time::Delay;

type AdcsHandle<'a> = WorkerHandle<'a, AdcsCommand, AdcsEvent>;

// Состояние системы ориентации и стабилизации.
// Хранит текущий режим работы и последние значения, используемые алгоритмом.
#[derive(Default)]
pub struct AdcsState {
    mode: AdcsMode,            // Текущий режим работы СОС.
    outer_b: Vector3<f32>,     // Последний измеренный вектор магнитного поля.
    coil_levels: Vector3<f32>, // Последние заданные уровни управления катушками.
}

// Реализация подсистемы СОС.
//
// M — конкретная реализация магнитометра, реализующая интерфейс Mag.
// A — конкретный драйвер катушек, реализующий интерфейс Coils.
// D — реализация задержки, соответствующая интерфейсу Delay.
// Благодаря обобщениям ядро управления не зависит от конкретных моделей устройств.
pub struct AdcsSystem<'a, M: Mag, A: Coils, I: Imu, S: SunSensors, D: Delay> {
    mag: M, // Объект для чтения магнитного поля.
    imu: I,
    coils: A,            // Объект для управления катушками.
    sun_sensors: S,      // Датчик освещености
    delay: D,            // Объект для организации временных задержек.
    state: AdcsState,    // Текущее состояние СОС.
    bdot: BdotAlgorithm, // Экземпляр алгоритма B-dot.
    dt: Option<u64>,
    prev_measurement_time: Option<Instant>,
    handle: AdcsHandle<'a>,
}

// Реализуем методы для работы подсистемы СОС.
impl<'a, M: Mag, A: Coils, I: Imu, S: SunSensors, D: Delay> AdcsSystem<'a, M, A, I, S, D> {
    // Создаёт экземпляр СОС и принимает необходимые аппаратные компоненты.
    pub fn new(mag: M, imu: I, coils: A, sun_sensors: S, delay: D, handle: AdcsHandle<'a>) -> Self {
        Self {
            mag, // Сохраняем переданный магнитометр.
            imu,
            coils, // Сохраняем драйвер катушек.
            sun_sensors,
            delay,                         // Сохраняем механизм задержки.
            state: AdcsState::default(),   // Инициализируем состояние значениями по умолчанию.
            bdot: BdotAlgorithm::new(1.0), // Создаём алгоритм B-dot. 1.0 - нужно рассчитать коэффициент
            dt: None,
            prev_measurement_time: None,
            handle,
        }
    }

    // Метод асинхронный, поэтому операции ввода-вывода могут ожидать завершения
    // без обязательной блокировки всего асинхронного исполнителя.
    pub async fn run(&mut self) -> Result<(), AdcsError> {
        let result = self.run_loop().await;

        // Сбросить режим, предыдущие измерения и историю B-dot.
        self.reset();

        self.coils
            .disable()
            .map_err(|_| AdcsError::CoilsStopError)?;

        result
    }

    pub async fn run_loop(&mut self) -> Result<(), AdcsError> {
        loop {
            // self.handle_commands().await;

            // let idle = self.state.mode == AdcsMode::Idle;
            // if idle {
            //     self.coils
            //         .disable()
            //         .map_err(|_| AdcsError::CoilsStopError)?;
            // }
            self.coils
                .disable()
                .map_err(|_| AdcsError::CoilsStopError)?;

            match self.read_mag().await {
                Ok(()) => {
                    let b = self.state.outer_b;
                    info!("Mag: x={} y={} z={}", b.x, b.y, b.z);
                }
                Err(_) => info!("Magnetometer read failed"),
            }

            match self.imu.read_sample().await {
                Ok(sample) => {
                    let [x, y, z] = sample.angular_velocity_rad_s;
                    info!("Gyro [rad/s]: x={} y={} z={}", x, y, z);
                }
                Err(_) => info!("IMU read failed"),
            }

            match self.sun_sensors.read().await {
                Ok(illum) => {
                    info!(
                        "Lux: +X={} -X={} +Y={} -Y={} +Z={} -Z={}",
                        illum.x_pos,
                        illum.x_neg,
                        illum.y_pos,
                        illum.y_neg,
                        illum.z_pos,
                        illum.z_neg,
                    );
                }
                Err(_) => info!("Sun sensors read failed"),
            }

            // self.apply_control().await?;
            self.delay.delay(Duration::from_millis(1000)).await;
        }
    }

    // Читает магнитное поле и сохраняет результат в состоянии СОС.
    async fn read_mag(&mut self) -> Result<(), AdcsError> {
        let b = self.mag.read().await.map_err(|_| AdcsError::MagReadError)?;
        let now = Instant::now();

        self.dt = self
            .prev_measurement_time
            .map(|prev| (now - prev).as_micros());
        self.prev_measurement_time = Some(now);
        self.state.outer_b = b;

        let _ = self.handle.event_tx.try_send(AdcsEvent::MeasuredB(b));

        Ok(())
    }

    // Рассчитывает и применяет управление в зависимости от режима СОС.
    async fn apply_control(&mut self) -> Result<(), AdcsError> {
        match self.state.mode {
            // В режиме ожидания задаём нулевые уровни управления.
            AdcsMode::Idle => {
                self.state.coil_levels = Vector3::zeros();
            }

            // Режим гашения вращения спутника.
            AdcsMode::Detumbling => {
                // Проверяем, есть ли интервал между измерениями.
                let u = match self.dt {
                    Some(micros) if micros > 0 => {
                        let dt = Duration::from_micros(micros);

                        // B-dot рассчитывает управляющий вектор
                        // по магнитному полю и интервалу времени.
                        self.bdot.calc_control(self.state.outer_b, dt)
                    }
                    // Для первого измерения производную не вычисляем.
                    _ => Vector3::zeros(),
                };

                // Сохраняем рассчитанные уровни управления.
                self.state.coil_levels = u;
            }
        }

        self.coils
            .apply_pwm(self.state.coil_levels)
            .await
            .map_err(|_| AdcsError::CoilsPwmError)?;

        Ok(())
    }

    // Проверяет наличие ожидающей команды и выполняет её.
    async fn handle_commands(&mut self) {
        // Тестовый вариант, для сложных и долгих команд не подходит.
        // Если между вызовами этого метода придет слишком много команд, то часть может быть потеряна
        // из-за переполнения канала команд
        while let Ok(cmd) = self.handle.cmd_rx.try_receive() {
            info!("handle command: {:?}", cmd);

            match cmd {
                AdcsCommand::SetMode(mode) => {
                    self.set_mode(mode);
                }
            }
        }
    }

    // Переключает режим работы СОС.
    fn set_mode(&mut self, mode: AdcsMode) {
        // Выполняем действия только при фактическом изменении режима.
        if self.state.mode != mode {
            // Сбрасываем сохранённое состояние перед переключением.
            self.reset();

            // Устанавливаем новый режим работы.
            self.state.mode = mode;
        }
    }

    // Сбрасывает состояние СОС до значений по умолчанию.
    fn reset(&mut self) {
        self.state = AdcsState::default();
        self.bdot.reset();
        self.dt = None;
        self.prev_measurement_time = None;
    }
}
