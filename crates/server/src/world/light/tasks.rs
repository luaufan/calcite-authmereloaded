use calcite_lighting::{DataLayer, LightLayer};

pub const BATCH: usize = 1000;

pub enum Task {
    CheckBlock([i32; 3]),
    SectionStatus([i32; 3], bool),
    QueueData(LightLayer, [i32; 3], DataLayer),
    RetainData((i32, i32), bool),
    InitializeLight((i32, i32)),
    FinishInitialize((i32, i32), bool),
    LightChunk((i32, i32), bool),
    FinishLightChunk((i32, i32)),
    Forget((i32, i32)),
}
