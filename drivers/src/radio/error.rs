#[derive(Debug, PartialEq, defmt::Format)]
pub enum Sx1262Error {
    CreateInterfaceVariant,
    CreateLora,
    CreateModulationParams,
    CreateTxPacketParams,
    PrepareForTx,
    Tx,
    CreateRxPacketParams,
    PrepareForRx,
    Rx,
}
