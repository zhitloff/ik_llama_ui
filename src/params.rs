//! Parameter catalogue for ik_llama.cpp's llama-server.
//!
//! Each definition knows its CLI flag, a human description, default value and the kind of
//! control the UI should render. Only values that differ from the engine default are stored
//! as overrides, so the generated command line stays minimal and transparent.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Context,
    Gpu,
    Memory,
    Sampling,
    Server,
    Speculative,
    Ik,
    Extra,
}

impl Category {
    pub const ALL: [Category; 8] = [
        Category::Context,
        Category::Gpu,
        Category::Memory,
        Category::Sampling,
        Category::Server,
        Category::Speculative,
        Category::Ik,
        Category::Extra,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Category::Context => "context",
            Category::Gpu => "gpu",
            Category::Memory => "memory",
            Category::Sampling => "sampling",
            Category::Server => "server",
            Category::Speculative => "speculative",
            Category::Ik => "ik",
            Category::Extra => "extra",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Category::Context => "Контекст",
            Category::Gpu => "Видеокарта",
            Category::Memory => "Память и KV-кэш",
            Category::Sampling => "Сэмплинг",
            Category::Server => "Сервер",
            Category::Speculative => "Спекуляция",
            Category::Ik => "Особенности ik_llama",
            Category::Extra => "Дополнительно",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ParamKind {
    Bool,
    Int { min: i64, max: i64 },
    Float { min: f64, max: f64 },
    Text,
    Choice(&'static [&'static str]),
}

impl ParamKind {
    pub fn is_bool(self) -> bool {
        matches!(self, ParamKind::Bool)
    }

    pub fn is_choice(self) -> bool {
        matches!(self, ParamKind::Choice(_))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    /// Unique parameter key. For CLI flags it is the long flag without leading dashes.
    pub key: &'static str,
    /// Primary CLI flag passed to llama-server (empty for extra-args).
    pub flag: &'static str,
    /// Optional flag emitted when a default-on boolean is switched off.
    pub off_flag: Option<&'static str>,
    pub label: &'static str,
    pub desc: &'static str,
    pub category: Category,
    /// Engine default shown in the UI. Empty means "engine decides / not set".
    pub default: &'static str,
    pub placeholder: &'static str,
    pub kind: ParamKind,
}

impl ParamDef {
    pub fn takes_value(&self) -> bool {
        !matches!(self.kind, ParamKind::Bool)
    }

    /// Text for the flag badge in the UI.
    pub fn flag_label(&self) -> String {
        if self.flag.is_empty() {
            "доп. аргументы".to_string()
        } else if self.takes_value() {
            format!("{} …", self.flag)
        } else {
            self.flag.to_string()
        }
    }
}

const KV_TYPES: &[&str] = &[
    "f16", "bf16", "f32", "q8_0", "q5_1", "q5_0", "q4_1", "q4_0", "iq4_nl",
];
const ON_OFF_AUTO: &[&str] = &["on", "off", "auto"];
const SWITCH_AUTO: &[&str] = &["auto", "on", "off"];
const SPLIT_MODES: &[&str] = &["layer", "graph", "none"];
const MIROSTAT: &[&str] = &["0", "1", "2"];
const REASONING: &[&str] = &["auto", "on", "off"];
const REASONING_FORMAT: &[&str] = &["none", "deepseek", "deepseek-legacy"];
const WEBUI: &[&str] = &["auto", "llamacpp", "none"];
const EVICTION: &[&str] = &["variance", "fifo", "auto"];
const MLA: &[&str] = &["3", "2", "1", "0"];
const FP8: &[&str] = &["auto", "w8a16", "w8a8"];
const NVFP4: &[&str] = &["auto", "int8", "w4a4"];
const REDUCE_TYPE: &[&str] = &["f16", "f32"];

#[allow(clippy::too_many_arguments)]
const fn p(
    key: &'static str,
    flag: &'static str,
    off_flag: Option<&'static str>,
    label: &'static str,
    desc: &'static str,
    category: Category,
    default: &'static str,
    placeholder: &'static str,
    kind: ParamKind,
) -> ParamDef {
    ParamDef {
        key,
        flag,
        off_flag,
        label,
        desc,
        category,
        default,
        placeholder,
        kind,
    }
}

/// Every parameter exposed by the UI, grouped in the order categories are declared.
pub static PARAMS: &[ParamDef] = &[
    // ── Context ─────────────────────────────────────────────────────────────
    p(
        "ctx-size",
        "-c",
        None,
        "Размер контекста",
        "Максимальное контекстное окно в токенах. 0 — автоматически взять значение из метаданных модели.",
        Category::Context,
        "0",
        "0",
        ParamKind::Int {
            min: 0,
            max: 16_777_216,
        },
    ),
    p(
        "predict",
        "-n",
        None,
        "Лимит генерации",
        "Сколько токенов модель может сгенерировать за один ответ: -1 — без ограничения, -2 — до заполнения контекста.",
        Category::Context,
        "-1",
        "-1",
        ParamKind::Int {
            min: -2,
            max: 1_000_000,
        },
    ),
    p(
        "batch-size",
        "-b",
        None,
        "Размер батча",
        "Логический размер батча при обработке промпта. Больше — быстрее prefill, но выше потребление памяти. По умолчанию 2048.",
        Category::Context,
        "2048",
        "2048",
        ParamKind::Int {
            min: 1,
            max: 1_048_576,
        },
    ),
    p(
        "ubatch-size",
        "-ub",
        None,
        "Размер микро-батча",
        "Физический размер микро-батча. Влияет на пиковую память и скорость обработки длинного промпта. По умолчанию 512.",
        Category::Context,
        "512",
        "512",
        ParamKind::Int {
            min: 1,
            max: 1_048_576,
        },
    ),
    p(
        "keep",
        "--keep",
        None,
        "Сохранить токенов промпта",
        "Сколько токенов из начального промпта оставлять при сдвиге контекста. 0 — не сохранять, -1 — сохранять все.",
        Category::Context,
        "0",
        "0",
        ParamKind::Int {
            min: -1,
            max: 1_048_576,
        },
    ),
    p(
        "threads",
        "-t",
        None,
        "Потоки CPU",
        "Число потоков для генерации. Пусто — движок сам выберет число производительных ядер процессора.",
        Category::Context,
        "",
        "авто",
        ParamKind::Int { min: 1, max: 1024 },
    ),
    p(
        "threads-batch",
        "-tb",
        None,
        "Потоки для батча",
        "Число потоков для обработки промпта и батчей. Пусто — столько же, сколько потоков генерации.",
        Category::Context,
        "",
        "как у генерации",
        ParamKind::Int { min: 1, max: 1024 },
    ),
    p(
        "flash-attn",
        "--flash-attn",
        None,
        "Flash Attention",
        "Включает оптимизированное внимание. on — включено (по умолчанию в ik_llama.cpp), off — выключено, auto — выбрать движку.",
        Category::Context,
        "on",
        "on",
        ParamKind::Choice(ON_OFF_AUTO),
    ),
    p(
        "cache-type-k",
        "--cache-type-k",
        None,
        "Тип KV-кэша для K",
        "Тип данных ключей внимания. f16 — баланс качества и памяти; q8_0/q4_0 заметно экономят VRAM, но могут снижать качество.",
        Category::Context,
        "f16",
        "f16",
        ParamKind::Choice(KV_TYPES),
    ),
    p(
        "cache-type-v",
        "--cache-type-v",
        None,
        "Тип KV-кэша для V",
        "Тип данных значений внимания. Квантованный V-кэш экономит память, но сильнее влияет на качество, чем K-кэш.",
        Category::Context,
        "f16",
        "f16",
        ParamKind::Choice(KV_TYPES),
    ),
    p(
        "context-shift",
        "--context-shift",
        None,
        "Сдвиг контекста",
        "Автоматически освобождать начало контекста при переполнении: auto — решение движка, on/off — принудительно.",
        Category::Context,
        "auto",
        "auto",
        ParamKind::Choice(SWITCH_AUTO),
    ),
    // ── GPU ─────────────────────────────────────────────────────────────────
    p(
        "gpu-layers",
        "--gpu-layers",
        None,
        "Слоёв на GPU",
        "Сколько слоёв модели выгрузить в VRAM. -1 — автоматически (по умолчанию движка), 0 — только CPU, 99 — все слои, если помещаются.",
        Category::Gpu,
        "-1",
        "-1",
        ParamKind::Int { min: -1, max: 1024 },
    ),
    p(
        "split-mode",
        "--split-mode",
        None,
        "Разделение между GPU",
        "Как распределять модель между несколькими видеокартами: layer — слоями (по умолчанию), graph — тензорами и графом вычислений, none — одна GPU.",
        Category::Gpu,
        "layer",
        "layer",
        ParamKind::Choice(SPLIT_MODES),
    ),
    p(
        "tensor-split",
        "--tensor-split",
        None,
        "Пропорции GPU",
        "Доли модели для каждой GPU через запятую, например 3,1 или 0.7,0.3. Пусто — поровну с учётом свободной памяти.",
        Category::Gpu,
        "",
        "например, 3,1",
        ParamKind::Text,
    ),
    p(
        "main-gpu",
        "--main-gpu",
        None,
        "Основная GPU",
        "Индекс GPU (с нуля) для служебных тензоров, KV-кэша и результатов в режимах none/row.",
        Category::Gpu,
        "0",
        "0",
        ParamKind::Int { min: 0, max: 64 },
    ),
    p(
        "device",
        "--device",
        None,
        "Устройства",
        "Список устройств для выгрузки через запятую: например CUDA0,CUDA1 или none, чтобы считать только на CPU. Пусто — авто.",
        Category::Gpu,
        "",
        "CUDA0,CUDA1",
        ParamKind::Text,
    ),
    p(
        "fit",
        "--fit",
        None,
        "Автоподбор выгрузки (--fit)",
        "Экспериментально: движок сам определяет, какие тензоры выгрузить на GPU, чтобы модель поместилась в память.",
        Category::Gpu,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "fit-margin",
        "--fit-margin",
        None,
        "Запас для --fit, МиБ",
        "Страховочный запас памяти в МиБ, который --fit оставляет свободным на каждом устройстве.",
        Category::Gpu,
        "",
        "авто",
        ParamKind::Int {
            min: 0,
            max: 1_048_576,
        },
    ),
    p(
        "cpu-moe",
        "--cpu-moe",
        None,
        "MoE-эксперты в RAM",
        "Держать все веса экспертов MoE в оперативной памяти CPU — полезно, когда эксперты не помещаются в VRAM.",
        Category::Gpu,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "n-cpu-moe",
        "--n-cpu-moe",
        None,
        "Эксперты первых N слоёв в RAM",
        "Оставить в оперативной памяти экспертов только первых N слоёв MoE-модели; остальные по возможности уйдут на GPU.",
        Category::Gpu,
        "",
        "0",
        ParamKind::Int { min: 0, max: 1024 },
    ),
    p(
        "run-time-repack",
        "--run-time-repack",
        None,
        "Перепаковка тензоров",
        "Перепаковывать веса на лету, если доступен оптимизированный вариант. Обычно ускоряет инференс на CPU, но чуть замедляет загрузку.",
        Category::Gpu,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "max-extra-alloc",
        "--max-extra-alloc",
        None,
        "Доп. VRAM планировщика, МиБ",
        "Максимальный дополнительный объём VRAM на GPU, который планировщик может выделить для более эффективного графа. По умолчанию 256.",
        Category::Gpu,
        "",
        "256",
        ParamKind::Int {
            min: 0,
            max: 1_048_576,
        },
    ),
    p(
        "scheduler-async",
        "--scheduler-async",
        None,
        "Асинхронный планировщик",
        "Асинхронно вычислять графы в режиме split-mode graph (может ускорить multi-GPU).",
        Category::Gpu,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "cuda-params",
        "--cuda-params",
        None,
        "Параметры CUDA",
        "Дополнительные CUDA-параметры движка через запятую (передаются как -cuda). Для тонкой настройки под конкретную сборку.",
        Category::Gpu,
        "",
        "параметр=значение,…",
        ParamKind::Text,
    ),
    // ── Memory / KV ─────────────────────────────────────────────────────────
    p(
        "cache-ram",
        "--cache-ram",
        None,
        "RAM-кэш промптов, МиБ",
        "Максимальный размер кэша обработанных промптов в оперативной памяти: -1 — без лимита, 0 — отключить. По умолчанию 8192.",
        Category::Memory,
        "8192",
        "8192",
        ParamKind::Int {
            min: -1,
            max: 4_194_304,
        },
    ),
    p(
        "cache-ram-similarity",
        "--cache-ram-similarity",
        None,
        "Порог схожести кэша",
        "Минимальная доля совпадения нового промпта с записью кэша (0..1), чтобы её переиспользовать. По умолчанию 0.5.",
        Category::Memory,
        "0.5",
        "0.5",
        ParamKind::Float { min: 0.0, max: 1.0 },
    ),
    p(
        "ctx-checkpoints",
        "--ctx-checkpoints",
        None,
        "Контекстные чекпоинты",
        "Максимум сохраняемых чекпоинтов контекста на слот. Ускоряют возврат к длинному системному промпту. По умолчанию 32.",
        Category::Memory,
        "32",
        "32",
        ParamKind::Int { min: 0, max: 4096 },
    ),
    p(
        "ctx-checkpoints-interval",
        "--ctx-checkpoints-interval",
        None,
        "Интервал чекпоинтов",
        "Минимальное число токенов между чекпоинтами. 0 или меньше — отключить создание чекпоинтов.",
        Category::Memory,
        "",
        "авто",
        ParamKind::Int {
            min: -1,
            max: 16_777_216,
        },
    ),
    p(
        "ctx-checkpoints-eviction",
        "--ctx-checkpoints-eviction",
        None,
        "Вытеснение чекпоинтов",
        "Стратегия удаления старых чекпоинтов: variance — равномерное покрытие (по умолчанию), fifo — самые старые первыми, auto — выбор движка.",
        Category::Memory,
        "variance",
        "variance",
        ParamKind::Choice(EVICTION),
    ),
    p(
        "swa-compress",
        "--swa-compress",
        None,
        "Сжатие SWA-кэша",
        "Выделять слои скользящего окна (SWA) под размер окна, а не под весь контекст. Заметно экономит память на моделях с SWA.",
        Category::Memory,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "mlock",
        "--mlock",
        None,
        "Блокировать в RAM (mlock)",
        "Принудительно удерживать модель в оперативной памяти, не позволяя системе выгрузить её в swap. Нужны права/лимиты ОС.",
        Category::Memory,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "no-mmap",
        "--no-mmap",
        None,
        "Без mmap",
        "Не использовать отображение файла в память: модель загрузится в RAM целиком. Старт медленнее, но меньше страничных отказов при нехватке памяти.",
        Category::Memory,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "k-cache-hadamard",
        "--k-cache-hadamard",
        None,
        "Hadamard для K-кэша",
        "Применять преобразование Адамара к K-кэшу (может улучшить качество при квантованном KV-кэше).",
        Category::Memory,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "v-cache-hadamard",
        "--v-cache-hadamard",
        None,
        "Hadamard для V-кэша",
        "Применять преобразование Адамара к V-кэшу (может улучшить качество при квантованном KV-кэше).",
        Category::Memory,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "numa",
        "--numa",
        None,
        "Стратегия NUMA",
        "Оптимизация для NUMA-систем: distribute — равномерно по узлам, isolate — только на узле запуска, numactl — карта от numactl.",
        Category::Memory,
        "",
        "distribute",
        ParamKind::Text,
    ),
    // ── Sampling ────────────────────────────────────────────────────────────
    p(
        "temp",
        "--temp",
        None,
        "Температура",
        "Случайность генерации: ниже — предсказуемее, выше — разнообразнее. 0 — жадный выбор. По умолчанию 0.8.",
        Category::Sampling,
        "0.8",
        "0.8",
        ParamKind::Float {
            min: 0.0,
            max: 10.0,
        },
    ),
    p(
        "top-k",
        "--top-k",
        None,
        "Top-K",
        "Ограничить выборку K самыми вероятными токенами. 0 — отключить. По умолчанию 40.",
        Category::Sampling,
        "40",
        "40",
        ParamKind::Int {
            min: 0,
            max: 1_000_000,
        },
    ),
    p(
        "top-p",
        "--top-p",
        None,
        "Top-P (nucleus)",
        "Ядерная выборка: оставлять минимальный набор токенов с суммарной вероятностью top-p. 1.0 — отключить. По умолчанию 0.95.",
        Category::Sampling,
        "0.95",
        "0.95",
        ParamKind::Float { min: 0.0, max: 1.0 },
    ),
    p(
        "min-p",
        "--min-p",
        None,
        "Min-P",
        "Отсекать токены, чья вероятность ниже min-p от вероятности лидера. 0 — отключить. По умолчанию 0.05.",
        Category::Sampling,
        "0.05",
        "0.05",
        ParamKind::Float { min: 0.0, max: 1.0 },
    ),
    p(
        "repeat-penalty",
        "--repeat-penalty",
        None,
        "Штраф за повторы",
        "Штраф за повторение токенов. 1.0 — отключён (по умолчанию); значения около 1.05–1.2 уменьшают зацикливание.",
        Category::Sampling,
        "1.0",
        "1.0",
        ParamKind::Float {
            min: 0.0,
            max: 10.0,
        },
    ),
    p(
        "repeat-last-n",
        "--repeat-last-n",
        None,
        "Окно штрафа повторов",
        "Сколько последних токенов учитывать для штрафа повторов. 0 — отключить, -1 — весь контекст. По умолчанию 64.",
        Category::Sampling,
        "64",
        "64",
        ParamKind::Int {
            min: -1,
            max: 16_777_216,
        },
    ),
    p(
        "presence-penalty",
        "--presence-penalty",
        None,
        "Presence penalty",
        "Штраф за само присутствие токена в предыдущем тексте. 0.0 — отключён.",
        Category::Sampling,
        "0.0",
        "0.0",
        ParamKind::Float {
            min: -5.0,
            max: 5.0,
        },
    ),
    p(
        "frequency-penalty",
        "--frequency-penalty",
        None,
        "Frequency penalty",
        "Штраф пропорционально частоте токена в предыдущем тексте. 0.0 — отключён.",
        Category::Sampling,
        "0.0",
        "0.0",
        ParamKind::Float {
            min: -5.0,
            max: 5.0,
        },
    ),
    p(
        "dry-multiplier",
        "--dry-multiplier",
        None,
        "DRY multiplier",
        "Сила DRY-штрафа за повторяющиеся последовательности токенов. 0.0 — отключён.",
        Category::Sampling,
        "0.0",
        "0.0",
        ParamKind::Float {
            min: 0.0,
            max: 10.0,
        },
    ),
    p(
        "xtc-probability",
        "--xtc-probability",
        None,
        "XTC probability",
        "Вероятность применения XTC-сэмплера, который обрезает экстремально маловероятные и слишком вероятные токены. 0.0 — отключён.",
        Category::Sampling,
        "0.0",
        "0.0",
        ParamKind::Float { min: 0.0, max: 1.0 },
    ),
    p(
        "mirostat",
        "--mirostat",
        None,
        "Mirostat",
        "Алгоритм поддержания целевой энтропии: 0 — выключен (по умолчанию), 1 — Mirostat, 2 — Mirostat 2.0.",
        Category::Sampling,
        "0",
        "0",
        ParamKind::Choice(MIROSTAT),
    ),
    p(
        "mirostat-lr",
        "--mirostat-lr",
        None,
        "Mirostat η (learning rate)",
        "Скорость обучения Mirostat. По умолчанию 0.1.",
        Category::Sampling,
        "0.1",
        "0.1",
        ParamKind::Float { min: 0.0, max: 1.0 },
    ),
    p(
        "mirostat-ent",
        "--mirostat-ent",
        None,
        "Mirostat τ (target entropy)",
        "Целевая энтропия Mirostat. По умолчанию 5.0.",
        Category::Sampling,
        "5.0",
        "5.0",
        ParamKind::Float {
            min: 0.0,
            max: 100.0,
        },
    ),
    p(
        "dynatemp-range",
        "--dynatemp-range",
        None,
        "Диапазон динамической температуры",
        "Разброс динамической температуры вокруг --temp. 0.0 — отключено.",
        Category::Sampling,
        "0.0",
        "0.0",
        ParamKind::Float {
            min: 0.0,
            max: 10.0,
        },
    ),
    p(
        "seed",
        "--seed",
        None,
        "Seed",
        "Сид генератора случайных чисел. -1 — случайный при каждом запуске; фиксированное число делает генерацию воспроизводимой.",
        Category::Sampling,
        "-1",
        "-1",
        ParamKind::Int {
            min: -1,
            max: 4_294_967_295,
        },
    ),
    p(
        "ignore-eos",
        "--ignore-eos",
        None,
        "Игнорировать EOS",
        "Не останавливать генерацию на токене конца последовательности (полезно для принудительного продолжения текста).",
        Category::Sampling,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "penalize-nl",
        "--penalize-nl",
        None,
        "Штрафовать переводы строк",
        "Учитывать символ перевода строки как обычный токен при штрафе повторов.",
        Category::Sampling,
        "false",
        "",
        ParamKind::Bool,
    ),
    // ── Server ──────────────────────────────────────────────────────────────
    p(
        "host",
        "--host",
        None,
        "Адрес сервера",
        "IP-адрес, на котором слушает HTTP-сервер. 127.0.0.1 — только этот компьютер; 0.0.0.0 — доступ из локальной сети.",
        Category::Server,
        "127.0.0.1",
        "127.0.0.1",
        ParamKind::Text,
    ),
    p(
        "port",
        "--port",
        None,
        "Порт",
        "TCP-порт HTTP API и встроенного веб-интерфейса. По умолчанию 8080.",
        Category::Server,
        "8080",
        "8080",
        ParamKind::Int { min: 1, max: 65535 },
    ),
    p(
        "api-key",
        "--api-key",
        None,
        "API-ключ",
        "Ключ авторизации запросов (заголовок Authorization: Bearer …). Пусто — сервер доступен без ключа.",
        Category::Server,
        "",
        "не задан",
        ParamKind::Text,
    ),
    p(
        "alias",
        "--alias",
        None,
        "Псевдоним модели",
        "Имя модели в API (/v1/models) и веб-интерфейсе. Пусто — имя из метаданных модели.",
        Category::Server,
        "",
        "из модели",
        ParamKind::Text,
    ),
    p(
        "parallel",
        "--parallel",
        None,
        "Параллельные слоты",
        "Число параллельно обслуживаемых последовательностей (слотов). Больше — выше пропускная способность, но больше KV-кэш. По умолчанию 1.",
        Category::Server,
        "1",
        "1",
        ParamKind::Int { min: 1, max: 256 },
    ),
    p(
        "cont-batching",
        "--cont-batching",
        Some("--no-cont-batching"),
        "Непрерывный батчинг",
        "Динамически добавлять новые запросы в текущий батч (включено по умолчанию). Выключите, если нужна строгая очередность.",
        Category::Server,
        "true",
        "",
        ParamKind::Bool,
    ),
    p(
        "threads-http",
        "--threads-http",
        None,
        "HTTP-потоки",
        "Число потоков обработки HTTP-запросов. Пусто — значение движка по умолчанию.",
        Category::Server,
        "",
        "авто",
        ParamKind::Int { min: 1, max: 1024 },
    ),
    p(
        "timeout",
        "--timeout",
        None,
        "Таймаут HTTP, с",
        "Таймаут чтения/записи HTTP-соединения в секундах. По умолчанию 600.",
        Category::Server,
        "600",
        "600",
        ParamKind::Int {
            min: 1,
            max: 86_400,
        },
    ),
    p(
        "metrics",
        "--metrics",
        None,
        "Метрики Prometheus",
        "Включить эндпоинт /metrics. Панель использует его для показа скорости генерации, prefill и заполнения KV-кэша. Включён по умолчанию.",
        Category::Server,
        "true",
        "",
        ParamKind::Bool,
    ),
    p(
        "memory",
        "--memory",
        None,
        "Эндпоинт /memory",
        "Включить эндпоинт /memory с отчётом об использовании памяти по устройствам.",
        Category::Server,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "no-slots",
        "--no-slots",
        None,
        "Отключить /slots",
        "Отключить эндпоинт мониторинга слотов /slots.",
        Category::Server,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "webui",
        "--webui",
        None,
        "Встроенный WebUI",
        "Какой веб-интерфейс отдавать: auto — стандартный, llamacpp — классический интерфейс llama.cpp, none — отключить.",
        Category::Server,
        "auto",
        "auto",
        ParamKind::Choice(WEBUI),
    ),
    p(
        "jinja",
        "--jinja",
        None,
        "Jinja-шаблоны чата",
        "Использовать встроенный Jinja-движок для chat-шаблонов из метаданных модели. Нужен для многих современных моделей и инструментов (tool calling). Включён по умолчанию — без него WebUI может выдавать «this custom template is not supported, try using --jinja».",
        Category::Server,
        "true",
        "",
        ParamKind::Bool,
    ),
    p(
        "reasoning",
        "--reasoning",
        None,
        "Режим размышлений",
        "Разрешено ли модели «думать»: auto — по шаблону модели, on — включить, off — выключить.",
        Category::Server,
        "auto",
        "auto",
        ParamKind::Choice(REASONING),
    ),
    p(
        "reasoning-format",
        "--reasoning-format",
        None,
        "Формат reasoning",
        "Как возвращать размышления в API: none — оставлять в content, deepseek — выносить в reasoning_content, deepseek-legacy — оба варианта.",
        Category::Server,
        "none",
        "none",
        ParamKind::Choice(REASONING_FORMAT),
    ),
    p(
        "reasoning-budget",
        "--reasoning-budget",
        None,
        "Бюджет размышлений, токены",
        "Лимит токенов на размышление: -1 — без лимита, 0 — сразу завершать размышление, N — бюджет в токенах.",
        Category::Server,
        "-1",
        "-1",
        ParamKind::Int {
            min: -1,
            max: 1_000_000,
        },
    ),
    p(
        "chat-template-kwargs",
        "--chat-template-kwargs",
        None,
        "Параметры Jinja-шаблона",
        "JSON-объект с дополнительными параметрами для Jinja-шаблона чата, например {\"enable_thinking\":false}.",
        Category::Server,
        "",
        "{\"enable_thinking\": false}",
        ParamKind::Text,
    ),
    p(
        "no-warmup",
        "--no-warmup",
        None,
        "Без прогрева",
        "Пропустить прогревочный прогон модели при запуске. Сервер поднимется быстрее, но первый запрос будет медленнее.",
        Category::Server,
        "false",
        "",
        ParamKind::Bool,
    ),
    // ── Speculative decoding ────────────────────────────────────────────────
    p(
        "model-draft",
        "--model-draft",
        None,
        "Драфт-модель",
        "Путь к маленькой «драфт»-модели для спекулятивного декодирования. Основная модель проверяет её догадки и генерирует быстрее.",
        Category::Speculative,
        "",
        "путь к *.gguf",
        ParamKind::Text,
    ),
    p(
        "spec-type",
        "--spec-type",
        None,
        "Тип спекуляции",
        "Спекулятивный этап: draft, mtp, ngram-cache, ngram-simple, ngram-mod, suffix и их параметры, например draft:n_max=4 или mtp:n_max=1.",
        Category::Speculative,
        "",
        "draft:n_max=4",
        ParamKind::Text,
    ),
    p(
        "spec-autotune",
        "--spec-autotune",
        None,
        "Автоподбор спекуляции",
        "Автоматически настраивать параметры спекулятивного декодирования для максимума токенов в секунду.",
        Category::Speculative,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "gpu-layers-draft",
        "--gpu-layers-draft",
        None,
        "Слоёв драфт-модели на GPU",
        "Сколько слоёв драфт-модели выгрузить в VRAM. Пусто — как у основной модели.",
        Category::Speculative,
        "",
        "как у основной",
        ParamKind::Int { min: -1, max: 1024 },
    ),
    p(
        "ctx-size-draft",
        "--ctx-size-draft",
        None,
        "Контекст драфт-модели",
        "Размер контекста драфт-модели. Пусто — из метаданных драфт-модели или контекст основной.",
        Category::Speculative,
        "",
        "из модели",
        ParamKind::Int {
            min: 0,
            max: 16_777_216,
        },
    ),
    p(
        "threads-draft",
        "--threads-draft",
        None,
        "Потоки драфт-модели",
        "Число потоков CPU для драфт-модели. Пусто — как у основной модели.",
        Category::Speculative,
        "",
        "как у основной",
        ParamKind::Int { min: 1, max: 1024 },
    ),
    p(
        "p-split",
        "--p-split",
        None,
        "Вероятность p-split",
        "Вероятность разделения в спекулятивном декодировании (тонкая настройка). Пусто — значение движка по умолчанию.",
        Category::Speculative,
        "",
        "авто",
        ParamKind::Float { min: 0.0, max: 1.0 },
    ),
    // ── ik_llama.cpp specifics ──────────────────────────────────────────────
    p(
        "mla-use",
        "--mla-use",
        None,
        "Режим MLA",
        "Multi-head Latent Attention: 0 — стандартное внимание, 1 — MLA с K и Vᵀ-кэшем, 2 — только K-кэш, 3 — лучший из двух вариантов (по умолчанию).",
        Category::Ik,
        "3",
        "3",
        ParamKind::Choice(MLA),
    ),
    p(
        "dsa",
        "--dsa",
        None,
        "Разреженное внимание DSA",
        "Включить DSA (DeepSeek Sparse Attention) для поддерживаемых моделей (GLM-DSA, MiniMax-M3 на CPU-бэкенде).",
        Category::Ik,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "dsa-top-k",
        "--dsa-top-k",
        None,
        "DSA top-k",
        "Переопределить top-k индексора DSA. -1 — использовать значение из конфигурации модели.",
        Category::Ik,
        "-1",
        "-1",
        ParamKind::Int {
            min: -1,
            max: 1_000_000,
        },
    ),
    p(
        "grouped-expert-routing",
        "--grouped-expert-routing",
        None,
        "Групповая маршрутизация экспертов",
        "Включить grouped expert routing для архитектур вроде BailingMoE V2. Может ускорять MoE-модели.",
        Category::Ik,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "merge-qkv",
        "--merge-qkv",
        None,
        "Объединять Q, K, V",
        "Объединять веса Q, K и V в один тензор для более быстрого внимания, если архитектура это поддерживает.",
        Category::Ik,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "merge-up-gate-experts",
        "--merge-up-gate-experts",
        None,
        "Объединять up/gate экспертов",
        "Объединять тензоры ffn_up и gate экспертов MoE для ускорения вычислений.",
        Category::Ik,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "graph-reuse",
        "--graph-reuse",
        Some("--no-graph-reuse"),
        "Переиспользование графов",
        "Переиспользовать вычисленные графы между запросами (включено по умолчанию). Выключите только при отладке или странных ошибках.",
        Category::Ik,
        "true",
        "",
        ParamKind::Bool,
    ),
    p(
        "validate-quants",
        "--validate-quants",
        None,
        "Проверять кванты при загрузке",
        "Проверять корректность квантованных данных при загрузке модели. Надёжнее, но старт заметно медленнее.",
        Category::Ik,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "graph-reduce-type",
        "--graph-reduce-type",
        None,
        "Тип обмена между GPU",
        "Тип данных для обмена между GPU в режиме split-mode graph: f16 (быстрее, по умолчанию) или f32 (точнее).",
        Category::Ik,
        "f16",
        "f16",
        ParamKind::Choice(REDUCE_TYPE),
    ),
    p(
        "graph-attn-precision",
        "--graph-attn-precision",
        None,
        "Точность Flash Attention",
        "Точность вычисления Flash Attention в режиме split-mode graph: f16 (по умолчанию) или f32.",
        Category::Ik,
        "f16",
        "f16",
        ParamKind::Choice(REDUCE_TYPE),
    ),
    p(
        "attention-max-batch",
        "--attention-max-batch",
        None,
        "Батч внимания",
        "Максимальный батч для вычисления внимания, когда Flash Attention выключен. По умолчанию 256.",
        Category::Ik,
        "256",
        "256",
        ParamKind::Int {
            min: 1,
            max: 1_048_576,
        },
    ),
    p(
        "fp8-precision",
        "--fp8-precision",
        None,
        "Точность FP8",
        "Точность prefill для FP8-моделей на CUDA: auto — по метаданным, w8a16 — точнее, w8a8 — быстрее (нужны Ada/Blackwell).",
        Category::Ik,
        "auto",
        "auto",
        ParamKind::Choice(FP8),
    ),
    p(
        "nvfp4-precision",
        "--nvfp4-precision",
        None,
        "Точность NVFP4",
        "Точность NVFP4-моделей на Blackwell: auto — по метаданным, w4a4 — быстрее, int8 — точнее.",
        Category::Ik,
        "auto",
        "auto",
        ParamKind::Choice(NVFP4),
    ),
    p(
        "force-expert-offload-device",
        "--force-expert-offload-device",
        None,
        "Эксперты на устройство слоя",
        "Принудительно выгружать оставшихся в RAM экспертов на устройство слоя по умолчанию.",
        Category::Ik,
        "false",
        "",
        ParamKind::Bool,
    ),
    p(
        "moe-cache-mib",
        "--moe-cache-mib",
        None,
        "Кэш MoE на GPU, МиБ",
        "Бюджет GPU-кэша для экспертов MoE, остающихся в RAM, суммарно на все GPU. 0 — отключено.",
        Category::Ik,
        "0",
        "0",
        ParamKind::Int {
            min: 0,
            max: 4_194_304,
        },
    ),
    // ── Extra ───────────────────────────────────────────────────────────────
    p(
        "mmproj",
        "--mmproj",
        None,
        "Мультимодальный проектор",
        "Путь к файлу mmproj (*.gguf) для vision/audio-моделей. При выборе модели в одной папке панель пытается подставить его автоматически.",
        Category::Extra,
        "",
        "путь к mmproj.gguf",
        ParamKind::Text,
    ),
    p(
        "extra-args",
        "",
        None,
        "Свои аргументы",
        "Любые дополнительные флаги llama-server через пробел, например: --lora adapter.gguf --no-warmup. Кавычки поддерживаются.",
        Category::Extra,
        "",
        "--flag значение",
        ParamKind::Text,
    ),
];

pub fn find(key: &str) -> Option<&'static ParamDef> {
    PARAMS.iter().find(|p| p.key == key)
}

pub fn effective<'a>(overrides: &'a BTreeMap<String, String>, def: &'static ParamDef) -> &'a str {
    overrides
        .get(def.key)
        .map(String::as_str)
        .unwrap_or(def.default)
}

/// Store an override. Values matching the engine default (or empty values) remove the override.
pub fn set_value(overrides: &mut BTreeMap<String, String>, def: &ParamDef, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == def.default {
        overrides.remove(def.key);
    } else {
        overrides.insert(def.key.to_string(), trimmed.to_string());
    }
}

/// Remove unknown keys from a map loaded from disk (older/newer configs, typos).
pub fn sanitize_overrides(map: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for def in PARAMS {
        if let Some(v) = map.get(def.key) {
            set_value(&mut out, def, v);
        }
    }
    out
}

/// Validation of path-like parameters should not fail for relative paths that exist.
fn path_exists(value: &str) -> bool {
    std::path::Path::new(value).exists()
}

/// Validate a single override value. Returns a Russian error message on failure.
pub fn validate_value(def: &ParamDef, value: &str) -> Result<(), String> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(());
    }
    match def.kind {
        ParamKind::Bool => {
            if v != "true" && v != "false" {
                return Err("Ожидается true или false".into());
            }
        }
        ParamKind::Choice(choices) => {
            if !choices.contains(&v) {
                return Err(format!("Допустимые значения: {}", choices.join(", ")));
            }
        }
        ParamKind::Int { min, max } => {
            let n: i64 = v.parse().map_err(|_| "Введите целое число".to_string())?;
            if n < min || n > max {
                return Err(format!("Допустимый диапазон: {min}…{max}"));
            }
        }
        ParamKind::Float { min, max } => {
            let n: f64 = v
                .parse()
                .map_err(|_| "Введите число, например 0.8".to_string())?;
            if !n.is_finite() || n < min || n > max {
                return Err(format!("Допустимый диапазон: {min}…{max}"));
            }
        }
        ParamKind::Text => {}
    }
    match def.key {
        "mmproj" | "model-draft" => {
            if !path_exists(v) {
                return Err("Файл не найден".into());
            }
        }
        "chat-template-kwargs" => {
            if let Err(err) = serde_json::from_str::<serde_json::Value>(v) {
                return Err(format!("Некорректный JSON: {err}"));
            }
            if !v.starts_with('{') {
                return Err("Ожидается JSON-объект в фигурных скобках".into());
            }
        }
        "extra-args" => {
            shell_split(v)?;
        }
        _ => {}
    }
    Ok(())
}

pub fn validate_overrides(overrides: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut errors = BTreeMap::new();
    for (key, value) in overrides {
        if let Some(def) = find(key)
            && let Err(msg) = validate_value(def, value)
        {
            errors.insert(key.clone(), msg);
        }
    }
    errors
}

/// Split a command-line string into tokens, honouring single quotes, double quotes and
/// backslash escapes. Returns a readable error on an unterminated quote.
pub fn shell_split(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut chars = input.chars().peekable();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    has_token = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                        has_token = true;
                    }
                }
                c if c.is_whitespace() => {
                    if has_token {
                        args.push(std::mem::take(&mut cur));
                        has_token = false;
                    }
                }
                c => {
                    cur.push(c);
                    has_token = true;
                }
            },
        }
    }
    if let Some(q) = quote {
        return Err(format!("Незакрытая кавычка {q}"));
    }
    if has_token {
        args.push(cur);
    }
    Ok(args)
}

/// Build the llama-server argument vector for a model path and parameter overrides.
/// Invalid extra-args are returned as an error; other invalid values are skipped (the UI
/// validates before calling start, so this is only a safety net).
pub fn build_args(
    model_path: &str,
    overrides: &BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    if !model_path.trim().is_empty() {
        args.push("-m".to_string());
        args.push(model_path.trim().to_string());
    }
    // Modern models (e.g. Gemma 4) ship custom Jinja chat templates; llama-server needs
    // --jinja for them. Enabled by default, can still be disabled via the "jinja" override.
    let jinja_on = overrides
        .get("jinja")
        .map(|v| v.trim() != "false")
        .unwrap_or(true);
    if jinja_on {
        args.push("--jinja".to_string());
    }
    // Metrics endpoint is also enabled by default so the dashboard has live telemetry.
    let metrics_on = overrides
        .get("metrics")
        .map(|v| v.trim() != "false")
        .unwrap_or(true);
    if metrics_on {
        args.push("--metrics".to_string());
    }
    for def in PARAMS {
        let Some(value) = overrides.get(def.key) else {
            continue;
        };
        let value = value.trim();
        if def.key == "jinja" || def.key == "metrics" {
            // Handled above (default-on).
            continue;
        }
        if def.key == "extra-args" {
            let extra = shell_split(value)?;
            args.extend(extra);
            continue;
        }
        match def.kind {
            ParamKind::Bool => match value {
                "true" => {
                    if !def.flag.is_empty() {
                        args.push(def.flag.to_string());
                    }
                }
                "false" => {
                    if let Some(off) = def.off_flag {
                        args.push(off.to_string());
                    }
                }
                _ => {}
            },
            _ => {
                if value.is_empty() || def.flag.is_empty() {
                    continue;
                }
                if validate_value(def, value).is_ok() {
                    args.push(def.flag.to_string());
                    args.push(value.to_string());
                }
            }
        }
    }
    Ok(args)
}

/// Quote one argument for display in a command preview (Windows and POSIX friendly).
pub fn quote_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    if arg.chars().any(|c| c.is_whitespace() || c == '"') {
        format!("\"{}\"", arg.replace('"', "\\\""))
    } else {
        arg.to_string()
    }
}

pub fn command_preview(
    engine: &str,
    model_path: &str,
    overrides: &BTreeMap<String, String>,
) -> String {
    let exe = if engine.trim().is_empty() {
        "llama-server".to_string()
    } else {
        crate::config::normalize_path_str(engine)
    };
    let model_path = crate::config::normalize_path_str(model_path);
    let mut line = quote_arg(&exe);
    match build_args(&model_path, overrides) {
        Ok(args) => {
            for a in args {
                line.push(' ');
                line.push_str(&quote_arg(&a));
            }
        }
        Err(err) => {
            line.push_str(&format!("  # ошибка: {err}"));
        }
    }
    line
}

/// Number of overrides that differ from the engine defaults.
pub fn changed_count(overrides: &BTreeMap<String, String>) -> usize {
    overrides.len()
}

/// Host/port the server will listen on, using overrides or engine defaults.
pub fn server_bind(overrides: &BTreeMap<String, String>) -> (String, u16) {
    let host = overrides
        .get("host")
        .map(String::as_str)
        .unwrap_or("127.0.0.1")
        .trim()
        .to_string();
    let port = overrides
        .get("port")
        .and_then(|p| p.trim().parse::<u16>().ok())
        .unwrap_or(8080);
    (
        if host.is_empty() {
            "127.0.0.1".to_string()
        } else {
            host
        },
        port,
    )
}

/// Host to use when connecting to the server from this machine.
pub fn connect_host(bind_host: &str) -> &str {
    match bind_host {
        "0.0.0.0" | "::" | "[::]" | "" => "127.0.0.1",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_keys_are_unique() {
        let mut keys: Vec<_> = PARAMS.iter().map(|p| p.key).collect();
        keys.sort_unstable();
        let len = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), len, "duplicate parameter key");
        assert!(PARAMS.len() > 60);
    }

    #[test]
    fn defaults_validate() {
        for def in PARAMS {
            if let Err(err) = validate_value(def, def.default) {
                panic!("{} default {:?} is invalid: {err}", def.key, def.default);
            }
        }
    }

    #[test]
    fn build_args_emits_only_overrides() {
        let mut o = BTreeMap::new();
        o.insert("ctx-size".into(), "16384".into());
        o.insert("flash-attn".into(), "off".into());
        o.insert("cont-batching".into(), "false".into());
        o.insert("graph-reuse".into(), "false".into());
        o.insert("metrics".into(), "true".into());
        o.insert("extra-args".into(), "--lora \"my adapter.gguf\"".into());
        let args = build_args("C:/models/m.gguf", &o).unwrap();
        assert_eq!(args[0], "-m");
        assert_eq!(args[1], "C:/models/m.gguf");
        assert!(args.windows(2).any(|w| w == ["-c", "16384"]));
        assert!(args.windows(2).any(|w| w == ["--flash-attn", "off"]));
        assert!(args.iter().any(|a| a == "--no-cont-batching"));
        assert!(args.iter().any(|a| a == "--no-graph-reuse"));
        assert!(args.iter().any(|a| a == "--metrics"));
        assert!(args.windows(2).any(|w| w == ["--lora", "my adapter.gguf"]));
        // Jinja and metrics are enabled by default.
        assert_eq!(args.iter().filter(|a| *a == "--jinja").count(), 1);
        assert_eq!(args.iter().filter(|a| *a == "--metrics").count(), 1);
        let mut off = BTreeMap::new();
        off.insert("jinja".to_string(), "false".to_string());
        off.insert("metrics".to_string(), "false".to_string());
        let off_args = build_args("C:/models/m.gguf", &off).unwrap();
        assert!(!off_args.iter().any(|a| a == "--jinja"));
        assert!(!off_args.iter().any(|a| a == "--metrics"));
    }

    #[test]
    fn set_value_drops_defaults_and_empties() {
        let def = find("port").unwrap();
        let mut o = BTreeMap::new();
        set_value(&mut o, def, "8080");
        assert!(o.is_empty());
        set_value(&mut o, def, "9000");
        assert_eq!(o.get("port").map(String::as_str), Some("9000"));
        set_value(&mut o, def, "  ");
        assert!(o.is_empty());
    }

    #[test]
    fn shell_split_handles_quotes() {
        assert_eq!(shell_split("a  b").unwrap(), vec!["a", "b"]);
        assert_eq!(
            shell_split("--lora \"a b.gguf\" c").unwrap(),
            vec!["--lora", "a b.gguf", "c"]
        );
        assert_eq!(shell_split("'x y'").unwrap(), vec!["x y"]);
        assert!(shell_split("\"oops").is_err());
    }

    #[test]
    fn validation_catches_bad_values() {
        assert!(validate_value(find("port").unwrap(), "70000").is_err());
        assert!(validate_value(find("temp").unwrap(), "abc").is_err());
        assert!(validate_value(find("cache-type-k").unwrap(), "q3_k").is_err());
        assert!(validate_value(find("chat-template-kwargs").unwrap(), "not json").is_err());
        assert!(validate_value(find("chat-template-kwargs").unwrap(), "{\"a\":1}").is_ok());
    }
}
