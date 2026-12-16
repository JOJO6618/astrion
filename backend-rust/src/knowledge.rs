//! Skills, memories, and browser preferences stored in the existing Host format.

pub mod browser;
mod browser_retention;
mod browser_sites;
pub mod global_memory;
pub mod migration;
pub(crate) mod prompt;
pub mod web;

include!("knowledge/project_tools.rs");

impl Knowledge {
    pub(crate) fn composer_menu(&self) -> io::Result<Vec<Value>> {
        skills::workspace_menu(self)
    }

    pub fn global_memory(&self) -> io::Result<global_memory::GlobalMemory> {
        global_memory::GlobalMemory::from_data(&self.data)
    }
}

#[cfg(test)]
#[path = "../../test/2026-11-24_Rust后端/knowledge_contract.rs"]
mod contract_tests;
#[cfg(test)]
#[path = "../../test/2026-11-24_Rust后端/knowledge_rest_contract.rs"]
mod rest_contract_tests;
