#[derive(Debug, PartialEq, defmt::Format)]
pub enum LoraError {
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
