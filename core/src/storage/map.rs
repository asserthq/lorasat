use core::fmt::Debug;

#[allow(async_fn_in_trait)]
pub trait MapStorage {
    type Key: Clone + Debug + Eq;
    type Error: Debug;

    async fn store(&mut self, key: &Self::Key, value: &[u8]) -> Result<(), Self::Error>;

    async fn load(
        &mut self,
        key: &Self::Key,
        buffer: &mut [u8],
    ) -> Result<Option<usize>, Self::Error>;

    async fn remove(&mut self, key: &Self::Key) -> Result<bool, Self::Error>;
}
