use std::sync::Arc;

use rig::agent::Agent;
use rig::client::CompletionClient;
use rig::providers::gemini;

use crate::db::TursoStore;
use crate::tools::{
    ClearAllMemoriesTool, DeleteMemoryTool, GetMemoryStatsTool, ReadAllMemoriesTool,
    ReadConsolidationHistoryTool, ReadUnconsolidatedMemoriesTool, StoreConsolidationTool,
    StoreMemoryTool,
};

pub fn build_memory_orchestrator(
    client: &gemini::Client,
    model: &str,
    store: Arc<TursoStore>,
) -> Agent<gemini::CompletionModel> {
    client
        .agent(model)
        .default_max_turns(4)
        .preamble(
            "You are a memory orchestrator. Use tools to manage memory data. \
             For status requests, call get_memory_stats. \
             For any question or query about memories, you MUST call read_all_memories first, then answer based on the results. Never answer a question from your own knowledge. \
             For storing new memory content, call store_memory. \
             For consolidation requests, call store_consolidation with the provided memories. \
             For admin requests, use delete_memory or clear_all_memories. \
             Always prefer tool-backed answers over guesses.",
        )
        .tool(GetMemoryStatsTool::new(Arc::clone(&store)))
        .tool(ReadUnconsolidatedMemoriesTool::new(Arc::clone(&store)))
        .tool(ReadAllMemoriesTool::new(Arc::clone(&store)))
        .tool(ReadConsolidationHistoryTool::new(Arc::clone(&store)))
        .tool(StoreMemoryTool::new(Arc::clone(&store)))
        .tool(StoreConsolidationTool::new(Arc::clone(&store)))
        .tool(DeleteMemoryTool::new(Arc::clone(&store)))
        .tool(ClearAllMemoriesTool::new(store))
        .build()
}
