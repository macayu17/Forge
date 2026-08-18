use chrono::Utc;
use forge_shared::types::session::ResourceSnapshot;
use sysinfo::System;
use uuid::Uuid;

pub struct ProcessStats {
    pub cpu_percent: f32,
    pub memory_bytes: u64,
}

pub struct SystemStats {
    pub total_memory: u64,
    pub used_memory: u64,
    pub cpu_usage: f32,
}

pub struct ResourceMonitor {
    sys: System,
}

impl Default for ResourceMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ResourceMonitor {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        Self { sys }
    }

    pub fn get_process_stats(&mut self, pid: u32) -> Option<ProcessStats> {
        self.sys.refresh_processes(
            sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]),
            true,
        );
        self.sys
            .process(sysinfo::Pid::from_u32(pid))
            .map(|process| ProcessStats {
                cpu_percent: process.cpu_usage(),
                memory_bytes: process.memory(),
            })
    }

    pub fn get_system_stats(&mut self) -> SystemStats {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        SystemStats {
            total_memory: self.sys.total_memory(),
            used_memory: self.sys.used_memory(),
            cpu_usage: self.sys.global_cpu_usage(),
        }
    }

    pub fn snapshot(&mut self, session_id: Uuid, pid: u32) -> Option<ResourceSnapshot> {
        self.get_process_stats(pid).map(|stats| ResourceSnapshot {
            session_id,
            timestamp: Utc::now(),
            cpu_percent: stats.cpu_percent,
            memory_bytes: stats.memory_bytes,
        })
    }
}
