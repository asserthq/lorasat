use sat_core::domain::BodyFace;

#[derive(Debug, PartialEq, defmt::Format)]
pub enum Veml6030Error {
    Init(BodyFace),
    Read(BodyFace),
}
