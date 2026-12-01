#[derive(Debug, PartialEq, defmt::Format)]
pub enum Bmi088Error {
    AccelInit,
    GyroInit,
    AccelConfig,
    GyroConfig,
    AccelRead,
    GyroRead,
    TempRead,
}
