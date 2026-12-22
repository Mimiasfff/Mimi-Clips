use std::{ptr::null_mut, time::Instant};
use windows_sys::{
    Wdk::Graphics::Direct3D::*,
    Win32::Foundation::{HANDLE, LUID},
};

struct Engine {
    card: LUID,
    node: u32,
    name: &'static str,
    busy: i64,
}

pub struct Meter {
    process: HANDLE,
    engines: Vec<Engine>,
    since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    pub percent: f64,
    pub engine: &'static str,
}

fn ask(kind: D3DKMT_QUERYSTATISTICS_TYPE, card: LUID, process: HANDLE, node: u32) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut query = D3DKMT_QUERYSTATISTICS { Type: kind, AdapterLuid: card, hProcess: process, ..Default::default() };
    query.Anonymous.QueryProcessNode.NodeId = node;
    (unsafe { D3DKMTQueryStatistics(&raw mut query) } == 0).then_some(query.QueryResult)
}

fn busy(card: LUID, process: HANDLE, node: u32) -> Option<i64> {
    ask(D3DKMT_QUERYSTATISTICS_PROCESS_NODE, card, process, node).map(|r| unsafe { r.ProcessNodeInformation.RunningTime })
}

fn name_of(adapter: u32, node: u32) -> &'static str {
    let mut data = D3DKMT_NODEMETADATA { NodeOrdinalAndAdapterIndex: node, ..Default::default() };
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: KMTQAITYPE_NODEMETADATA,
        pPrivateDriverData: (&raw mut data).cast(),
        PrivateDriverDataSize: size_of::<D3DKMT_NODEMETADATA>() as u32,
    };
    if unsafe { D3DKMTQueryAdapterInfo(&mut query) } != 0 {
        return "other";
    }
    let (kind, label) = (data.NodeData.EngineType, data.NodeData.FriendlyName);
    match kind {
        DXGK_ENGINE_TYPE_3D => "3D",
        DXGK_ENGINE_TYPE_VIDEO_DECODE => "video decode",
        DXGK_ENGINE_TYPE_VIDEO_ENCODE => "video encode",
        DXGK_ENGINE_TYPE_VIDEO_PROCESSING => "video processing",
        DXGK_ENGINE_TYPE_COPY => "copy",
        _ if String::from_utf16_lossy(&label).to_lowercase().contains("video") => "video codec",
        _ => "other",
    }
}

fn cards() -> Vec<D3DKMT_ADAPTERINFO> {
    let mut list = D3DKMT_ENUMADAPTERS2 { NumAdapters: 0, pAdapters: null_mut() };
    if unsafe { D3DKMTEnumAdapters2(&mut list) } != 0 || list.NumAdapters == 0 {
        return vec![];
    }
    let mut found = vec![D3DKMT_ADAPTERINFO::default(); list.NumAdapters as usize];
    list.pAdapters = found.as_mut_ptr();
    if unsafe { D3DKMTEnumAdapters2(&mut list) } != 0 {
        return vec![];
    }
    found.truncate(list.NumAdapters as usize);
    found
}

impl Meter {
    pub fn new(process: HANDLE) -> Self {
        let mut engines = vec![];
        for card in cards() {
            let nodes = ask(D3DKMT_QUERYSTATISTICS_ADAPTER, card.AdapterLuid, null_mut(), 0)
                .map_or(0, |r| unsafe { r.AdapterInformation.NodeCount })
                .min(64);
            for node in 0..nodes {
                let busy = busy(card.AdapterLuid, process, node).unwrap_or(0);
                engines.push(Engine { card: card.AdapterLuid, node, name: name_of(card.hAdapter, node), busy });
            }
            unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: card.hAdapter }) };
        }
        Self { process, engines, since: Instant::now() }
    }

    pub fn read(&mut self) -> Option<Load> {
        let elapsed = self.since.elapsed().as_secs_f64().max(0.001);
        self.since = Instant::now();
        let mut most: Option<Load> = None;
        for e in &mut self.engines {
            let Some(now) = busy(e.card, self.process, e.node) else { continue };
            let percent = (now - e.busy).max(0) as f64 / 1e5 / elapsed;
            e.busy = now;
            if most.is_none_or(|m| percent > m.percent) {
                most = Some(Load { percent, engine: e.name });
            }
        }
        most
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_reads_our_question_the_way_it_was_meant() {
        assert_eq!(size_of::<D3DKMT_QUERYSTATISTICS>(), 0x328);
        assert_eq!(std::mem::offset_of!(D3DKMT_QUERYSTATISTICS, QueryResult), 24);
    }

    #[test]
    fn a_program_that_draws_nothing_uses_no_graphics() {
        let mut meter = Meter::new(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() });
        std::thread::sleep(std::time::Duration::from_millis(20));
        if let Some(load) = meter.read() {
            assert!(load.percent < 5.0, "{load:?}");
        }
    }
}
