# Состояние drivers

Актуально на 2026-11-04.

## Новый SX1262 CSP interface

Использовать `sat_drivers::lora::Sx1262CspInterface` из `src/lora/csp_sx1262.rs`.

```rust,ignore
let control = Sx1262Control {
    reset,
    dio1,
    busy,
    rf_switch_rx: None,
    rf_switch_tx: None,
};

let mut config = Sx1262CspConfig::new(FREQUENCY_HZ, MTU as u8);
config.spreading_factor = SpreadingFactor::_9;
config.bandwidth = Bandwidth::_125KHz;
config.coding_rate = CodingRate::_4_5;
config.tx_power_dbm = 2;

let interface = Sx1262CspInterface::new(
    spi_device,
    control,
    Delay,
    config,
)
.await?;

let runner = RunnerBuilder::new(
    SATELLITE_ADDRESS,
    interface,
    &STACK_RESOURCES,
)?
.build();
```

Один LoRa packet содержит один полный CSP frame. Adapter не выполняет CSP parsing, routing, retries, fragmentation или MAC scheduling.

`max_frame_size` должен совпадать с `MTU` Runner и не превышать 255 bytes. Receive buffer меньше этого размера отклоняется до обращения к radio.

Настройки `TCXO`, `use_dcdc`, RF switch, frequency и TX power являются board-specific. Значения `Sx1262CspConfig::new()` подходят только как bring-up defaults и должны быть сверены со схемой модуля.

SX1268 управляется через `lora_phy::sx126x::Sx1262`, но его RF диапазон не включает 868 MHz. Для 868 MHz нужен соответствующий SX1262-class модуль.

## Стек хранения на готовых библиотеках

Состояние этого storage-раздела на 2026-11-09; результаты проверок приведены ниже.
Дата в начале файла относится к остальным разделам.

Новый путь: opaque bytes/выбранный вызывающим codec → `Storage` →
`sequential-storage =8.0.2` → `embedded-storage-async 0.4.1` → `AsyncW25Q64` → W25Q64.
`serde/postcard` используется typed helpers, но не обязателен для FIFO;
payload абонента остаётся opaque.

- `src/flash/asynchronous.rs` реализует стандартные `ReadNorFlash`, `NorFlash`,
  `MultiwriteNorFlash` через async SPI и async ожидание готовности.
- `src/storage/queue.rs`: `SequentialQueue<F, const BUFFER_SIZE: usize>` реализует
  `sat_core::storage::Storage` при `F: MultiwriteNorFlash` (нужен для `pop`).
  `new(flash, range)` проверяет конфигурацию без Flash I/O/форматирования;
  `into_inner()` возвращает backend без стирания. Внутренний scratch, uncached,
  без вытеснения непрочитанных записей; `Full` вместо overwrite.
- Лимит записи — минимум scratch, округлённого вниз по `max(READ_SIZE, WRITE_SIZE)`,
  вместимости erase-page за вычетом двух слов и item header, и `u16::MAX`.
  Использовать `max_entry_size()`, не считать лимитом весь `BUFFER_SIZE`;
  при переоткрытии scratch должен вмещать старые записи для `peek` **и** `pop`.
- В `Storage` сохранены `append/peek/pop/clear`, добавлены defaults
  `max_entry_size() = None`, `error_kind(&Error) = Other`; прежние реализации
  source-compatible. Категории: `Full`, `EntryTooLong`, `BufferTooSmall`,
  `CorruptEntry`, `Media`, `Other` (non-exhaustive); backend-детали ошибки сохраняются.
- `src/storage/sequential.rs`: `SatelliteStorage` проверяет независимые области
  телеметрии, данных АСП и Map конфигурации/состояния.
  `client_packet_queue::<N>()`/`telemetry_queue::<N>()` дают эксклюзивно заимствующие
  `SequentialQueue<BorrowedNorFlash<'_, F>, N>`, не split для нескольких tasks.
  `embedded-storage-async 0.4` не реализует `MultiwriteNorFlash` для `&mut F`, поэтому
  `BorrowedNorFlash<'a, F>` перенаправляет NOR-доступ: `new(&'a mut F) -> Self`,
  `into_inner(self) -> &'a mut F`. Маркер реализован только при исходном
  `F: MultiwriteNorFlash`: wrapper не создаёт capability и не добавляет свой журнал.
  Raw/typed API и `Postcard<T>` для Map сохранены.
  **`save_telemetry()` всё ещё разрешает overwrite**;
  `save_client_packet()` и оба FIFO-адаптера — нет.
- Это подготовка очереди для generic-потребителей, **не миграция подсистем**.
  `CommSystem`, протокол НС, firmware и бортовая разводка Flash не изменены.

Эксклюзивность нужна на всю цепочку `peek → process/application ACK → pop`.
Transport delivery/RDP ACK не обязательно означает сохранение получателем.
После ошибки, отмены или power loss слепой retry `append/pop` опасен дубликатами
или удалением следующей записи. `clear` стирает только свою partition, не атомарно.
Async SPI не даёт права безопасно отменять произвольную транзакцию/program/erase.
Recovery/CRC делегированы библиотеке: она может пропускать CRC-invalid записи,
но не гарантирует восстановление после произвольной порчи/torn erase.
Автоматической миграции layout/schema/legacy `FlashRing` нет.

API, пример композиции и команды проверки:
[STORAGE_STACK_RU.md](../docs/STORAGE_STACK_RU.md).
Проверено с `--locked --offline`: 51 drivers-тест (15 FIFO contract, 12 sequential,
3 RAM/KV, 21 W25Q); вместе с sat-core/sat-csp — 81 тест. Cortex-M check core/drivers
и ELF build sat-firmware прошли. Rustfmt изменённых файлов и diff-check прошли;
Clippy завершился с прежними предупреждениями вне storage. Новые тесты покрывают
reopen/wrap, изоляцию clear, generic API поверх AsyncW25Q64/mock SPI и byte-prefix
сбои append без rotation/pop. Это не hardware validation и не все power-fail сценарии.

## Ранее реализованные Storage API


### RAM

`src/storage/ram.rs`:

- `RamQueueStorage<ENTRY_SIZE, BLOCK_COUNT>` реализует `sat_core::storage::QueueStorage`:
  единая кольцевая FIFO переменных записей, без отдельного RAM-backend.
- После объединения с master очередь называется `RamQueueStorage`, а не `RamStorage`.
  `ENTRY_SIZE` ограничивает размер одной записи. Второй параметр задаёт число блоков
  выделения памяти, а не жёсткое количество записей.
- Пул содержит `BLOCK_COUNT * (ENTRY_SIZE + 4)` байт; размер доступен через
  `RamQueueStorage::CAPACITY_BYTES`. Каждая запись занимает фактическую длину плюс 4 байта.
  Запись и её заголовок могут пересекать границы блоков и конец кольца.
- В пустом пуле помещается `BLOCK_COUNT` записей максимальной длины; коротких может
  быть больше. Например, `RamQueueStorage<256, 16>` имеет пул 4160 байт и вмещает
  61 запись длиной 64 байта либо 16 записей длиной 256 байт.
- `append` возвращает `Full` без перезаписи, когда очередная запись не помещается.
  `peek` копирует старейшую запись без удаления, `pop` освобождает её байты.
- `stats()` возвращает `RamStorageStats`: размер пула, занятые/свободные байты
  (с учётом заголовков) и количество записей. Пул не включает фиксированные поля
  самого объекта, mutex и внешние буферы; это не автоматическое занятие всей RAM.
- `SharedQueue<M, Q>` оборачивает существующий `QueueStorage` в async-mutex и выдаёт
  два handles. Для `RamQueueStorage` доступен `stats().await`. Блокировка отпускается
  после каждой операции: сеть должна отправлять скопированную запись вне mutex.
  Удаляющий потребитель один; никто другой не должен делать `pop/clear` между
  его `peek` и последующим `pop`. Типы сами эти роли не ограничивают.
- `RamMapStorage<K, VALUE_SIZE, KEYS>` использует generic-ключ `K` и реализует
  актуальный `MapStorage` с associated type `Key` и передачей ключа по ссылке.
- RAM не переживает restart. `clear` логически освобождает записи, но не затирает
  гарантированно их прежние байты.

Проверки выше относятся к прежним ревизиям. После объединения с master `697ab7f`
ошибки конструктора `src/flash/w25q.rs` исправлены upstream. Без временного harness
прошла команда `cargo test -p sat-core -p sat-csp -p sat-drivers -p sat-subsystems
--no-default-features --features log --locked --offline`, включая RAM FIFO,
SharedQueue, storage-контракты и 69 Payload-тестов. `cargo check` этих четырёх
пакетов с default features для `thumbv7em-none-eabihf` также прошёл.

`cargo check -p host-sil --bin asp --locked --offline` проходит, но обычная сборка
ASP/GS на Windows не линкуется из-за отсутствующих `_defmt_*` symbols.
`cargo build -p host-sil --bins --locked --offline` дополнительно выявляет старый
CDH API в `host-sil/src/bin/sat/channels.rs`. `cargo check -p examples-std --bins
--locked --offline` блокируют отсутствующие `mock::phy` и `csp_demo::MTU`.
Полная сборка workspace и аппаратная проверка не подтверждены.
Ожидания переполнения в host-примерах адаптированы под байтовый бюджет.

### Удалённые прототипы

Неиспользуемые экспериментальный RAM-журнал и самодельное секторное Flash-хранилище
удалены вместе с экспортами, отдельными тестами и устаревшей документацией.
Текущие API: `QueueStorage`/`MapStorage`, `RamQueueStorage`/`RamMapStorage`.
Реализации старого трейта `KeyValueStorage` для W25Q64 нет.
Описание `SatelliteStorage` и typed helpers выше относится к прежнему стеку;
master заменил его модулями `storage/map.rs` и `storage/queue.rs`
с экспортами `open_map`/`open_queue`.

## Критичные устаревшие места

### Legacy protocol stack не собирается

`drivers/src/proto_impl/` зависит от удалённых `sat_core::comm::LinkLayer`, `RecvFrame`, `TransportLayer`, `TransportEvent` и `Socket`.

Legacy module сохранён под feature:

```toml
legacy-protocol = []
```

Команда ожидаемо падает:

```text
cargo check -p sat-drivers --features legacy-protocol
unresolved import sat_core::comm::link
```

Это не исправляется парой import changes: модель `LinkLayer -> TransportLayer` заменена CSP Runner и application-facing communication traits. Код нужно мигрировать или удалить после переноса оставшихся пользователей.

Затронуты:

- `client-device/src/main.rs` и `client-device/src/device.rs`;
- `ground-station/src/main.rs` и legacy transport mocks;
- `examples/std/tests/transport_srv_chunking.rs`.

`client-device` сейчас не собирается и требует перехода на простой CSP beacon decoder/datagram sender. `ground-station` требует перехода на `sat-csp` или новые core traits.

### Старое логирование удалено

SD-логгер и его модуль `sd` удалены после удаления core-трейта `Logger`.
Старый `tx_flash` сохранён только для просмотра в `examples/stm32f401/archive/tx_flash/`, вне Cargo-targets.
Новый Flash-стек использует `AsyncW25Q64`, `sequential-storage` и `QueueStorage`.
`FlashRing` пока сохранён отдельно для оставшихся legacy-пользователей.

### Legacy FlashRing нельзя использовать как новый Storage

`drivers/src/flash/ring.rs` оставлен без изменений, но его address model непоследователен:

- до `recover()` `head`/`tail` используются как offsets;
- `recover()` записывает в них absolute addresses;
- `append()`, `head()` и `tail()` повторно прибавляют `base`;
- `rewind()`/`read_next()` могут читать address `0` вместо `base`;
- нет `pop()` и `clear()`;
- overwrite не двигает head и может уничтожить unread data.

Это критично для ненулевого `base` и после recovery. Старый ring оставлен для
аппаратных примеров; для нового FIFO-кода предназначен `SequentialQueue` либо
заимствующий адаптер `SatelliteStorage` поверх Queue `sequential-storage`.
Открытие legacy-байтов новым API не мигрирует данные.

### Flash operations блокируют Embassy executor

Старый `W25Q64` использует blocking `embedded_hal::spi::SpiDevice` и polling `DelayNs`, поэтому SPI/program/erase в прежних аппаратных примерах блокируют executor.

Новый стек использует `AsyncW25Q64` с асинхронными SPI и ожиданием готовности. Старые примеры ещё не перенесены; для них прежнее ограничение сохраняется.

### lora-phy 3.0.1 может panic при плохом SPI response

В `lora-phy-3.0.1/src/sx126x/mod.rs` retention-list count используется до проверки диапазона. При неверном SPI response наблюдался panic `index out of bounds: the len is 9 but the index is 9`.

Новый adapter не может исправить panic внутри dependency. Перед hardware integration нужен upgrade/patch `lora-phy` и проверка BUSY/MISO/NSS/RESET/TCXO wiring.

### Cancellation safety radio не проверена на hardware

`CspInterface::receive()` может быть отменён Runner перед TX. Adapter заново вызывает `prepare_for_tx`/`prepare_for_rx`, но способность `lora-phy` и конкретного SX1262 восстанавливаться после отмены `rx().await` ещё не проверена на железе.

Это критично для реального чередования RX/TX. Нужен hardware test: начать RX, отменить ожидание передачей, отправить frame, снова принять frame.

## Устаревшее, но исправляется локально

### `Radio1262`

`drivers/src/lora/radio.rs` уже реализует `CspInterface`, но одновременно сохраняет legacy `PhyLayer`, жёстко задаёт SF12, TX 20 dBm, TCXO 1.8 V и DCDC. Он собирается, но дублирует новый adapter.

Миграция обычно локальная: заменить import/constructor на `Sx1262CspInterface` и передать `Sx1262CspConfig`. Старый тип пока оставлен для firmware/examples.

### Clippy старого drivers code

Строгий `cargo clippy -p sat-drivers --no-deps -- -D warnings` блокируют локальные замечания в:

- `flash/ring.rs` и `flash/mod.rs`: `is_multiple_of`, `is_none_or`;
- `coils`: module inception, слишком много constructor arguments;
- test build `coils/coils.rs`: unused `ComplexField`.

Эти замечания не меняют архитектуру и обычно исправляются несколькими строками. Они не относятся к новым LoRa/storage modules.

## Проверки

Проходят:

```text
cargo check -p sat-drivers
cargo check -p sat-drivers --target thumbv7em-none-eabihf
cargo test -p sat-drivers
```

RAM storage tests проверяют FIFO order, non-destructive `peek`, отсутствие truncation,
full queue и replace/remove config values. Исторический список выше не является
результатом запуска нового `queue_contract`. Для проверки storage-изменений владельцу
реализации выполнить отдельно:

```text
cargo test -p sat-drivers --test queue_contract
cargo test -p sat-drivers --test storage
cargo test -p sat-drivers --test sequential_storage
cargo test -p sat-drivers --test w25q_async
```

В этой docs-only задаче Cargo не запускался. NOR-модели и отдельные power-cut
сценарии не доказывают покрытие всех отказов и не заменяют испытания на железе.

Не проходит ожидаемо:

```text
cargo check -p sat-drivers --features legacy-protocol
```

Полный workspace нельзя проверять одной host-командой: firmware packages требуют свои Cortex-M targets/config. Проверять host и firmware packages нужно раздельно.
