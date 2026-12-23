use std::{
    os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle},
    ptr::null_mut,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Wdk::Graphics::Direct3D::*,
    Win32::{
        Foundation::{HANDLE, LUID},
        System::Threading::GetCurrentProcess,
    },
};

const LOOK: Duration = Duration::from_millis(100);
const LATE: f64 = 0.2;

struct Engine {
    card: LUID,
    node: u32,
    name: &'static str,
    busy: i64,
    worked: f64,
}

struct Meter {
    process: OwnedHandle,
    engines: Vec<Engine>,
    looked: Instant,
    watched: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    pub percent: f64,
    pub engine: &'static str,
}

pub struct Watch(Arc<Mutex<Meter>>);

pub fn ourselves() -> Option<OwnedHandle> {
    unsafe { BorrowedHandle::borrow_raw(GetCurrentProcess()) }.try_clone_to_owned().ok()
}

fn really_worked(booked: f64, passed: f64) -> f64 {
    if booked > passed * 1.5 { 0.0 } else { booked.max(0.0) }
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
    fn new(process: OwnedHandle) -> Self {
        let mut engines = vec![];
        for card in cards() {
            let nodes = ask(D3DKMT_QUERYSTATISTICS_ADAPTER, card.AdapterLuid, null_mut(), 0)
                .map_or(0, |r| unsafe { r.AdapterInformation.NodeCount })
                .min(64);
            for node in 0..nodes {
                let busy = busy(card.AdapterLuid, process.as_raw_handle(), node).unwrap_or(0);
                engines.push(Engine { card: card.AdapterLuid, node, name: name_of(card.hAdapter, node), busy, worked: 0.0 });
            }
            unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: card.hAdapter }) };
        }
        Self { process, engines, looked: Instant::now(), watched: 0.0 }
    }

    fn look(&mut self) {
        let passed = self.looked.elapsed().as_secs_f64();
        self.looked = Instant::now();
        let in_time = passed <= LATE;
        for e in &mut self.engines {
            let Some(now) = busy(e.card, self.process.as_raw_handle(), e.node) else { continue };
            if in_time {
                e.worked += really_worked((now - e.busy) as f64 / 1e7, passed);
            }
            e.busy = now;
        }
        if in_time {
            self.watched += passed;
        }
    }

    fn read(&mut self) -> Option<Load> {
        let watched = std::mem::take(&mut self.watched);
        let mut most: Option<Load> = None;
        for e in &mut self.engines {
            let percent = std::mem::take(&mut e.worked) * 100.0 / watched.max(LOOK.as_secs_f64());
            if most.is_none_or(|m| percent > m.percent) {
                most = Some(Load { percent, engine: e.name });
            }
        }
        most.filter(|_| watched > 0.0)
    }
}

impl Watch {
    pub fn start(process: OwnedHandle) -> Self {
        let meter = Arc::new(Mutex::new(Meter::new(process)));
        let ours = Arc::downgrade(&meter);
        thread::spawn(move || {
            while let Some(meter) = ours.upgrade() {
                meter.lock().unwrap_or_else(PoisonError::into_inner).look();
                drop(meter);
                thread::sleep(LOOK);
            }
        });
        Self(meter)
    }

    pub fn read(&self) -> Option<Load> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).read()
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
        let watch = Watch::start(ourselves().unwrap());
        thread::sleep(LOOK * 3);
        if let Some(load) = watch.read() {
            assert!(load.percent < 5.0, "{load:?}");
        }
    }

    #[test]
    #[ignore]
    fn what_looking_costs() {
        let mut meter = Meter::new(ourselves().unwrap());
        let start = Instant::now();
        (0..200).for_each(|_| meter.look());
        println!("{} engines: {:?} a look", meter.engines.len(), start.elapsed() / 200);
    }

    #[test]
    fn a_pause_booked_as_work_is_not_believed() {
        assert_eq!(really_worked(0.010, 0.1), 0.010);
        assert_eq!(really_worked(0.115, 0.1), 0.115, "a card with its hands full");
        assert_eq!(really_worked(2.066, 0.1), 0.0, "nobody works two seconds in a tenth of one");
        assert_eq!(really_worked(0.25, 0.1), 0.0);
        assert_eq!(really_worked(-1.0, 0.1), 0.0);
    }
}
