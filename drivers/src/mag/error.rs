#[derive(Debug, PartialEq, defmt::Format)]
pub enum Mmc5983Error {
    Init,
    Read,
}
