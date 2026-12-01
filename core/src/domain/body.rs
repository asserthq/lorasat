#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, defmt::Format)]
pub enum BodyFace {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

pub enum BodyAxis {
    X,
    Y,
    Z,
}
