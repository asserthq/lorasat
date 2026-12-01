#[derive(Debug, PartialEq, defmt::Format)]
pub enum Drv8833Error {
    LevelOutOfRange,
    SetPwm(u8),
    SleepPinMissing,
    SleepPinWrite,
}
