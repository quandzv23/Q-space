use std::sync::{Mutex, MutexGuard, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use crate::sysfs::{available_frequencies, nearest_frequency, read_sysfs, write_sysfs_verified, CPU0_GOV_PATH, CPU0_MAX_FREQ_PATH, CPU4_GOV_PATH, CPU4_MAX_FREQ_PATH, GPU_GOVERNOR_PATH, GPU_MAX_FREQ_PATH};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Profile { Balanced, Performance, BatterySaver }
impl Profile { pub fn from_jint(v:i32)->Option<Self>{match v{0=>Some(Self::Balanced),1=>Some(Self::Performance),2=>Some(Self::BatterySaver),_=>None}} }
static OP_LOCK:OnceLock<Mutex<()>>=OnceLock::new();
fn lock_operation()->MutexGuard<'static,()>{OP_LOCK.get_or_init(||Mutex::new(())).lock().unwrap_or_else(|p|p.into_inner())}
static ACTIVE:OnceLock<Mutex<Profile>>=OnceLock::new();
fn active()->&'static Mutex<Profile>{ACTIVE.get_or_init(||Mutex::new(Profile::Balanced))}
fn set_active(p:Profile){*active().lock().unwrap_or_else(|e|e.into_inner())=p;}
pub fn current_profile_index()->i32{*active().lock().unwrap_or_else(|e|e.into_inner()) as i32}
const V2:&str="QSPACE_PROFILE_SNAPSHOT_V2";
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct DefaultsSnapshot{pub cpu0_governor:String,pub cpu4_governor:String,pub cpu0_max_freq:String,pub cpu4_max_freq:String,pub gpu_max_freq:String,pub gpu_governor:String,pub gpu_governor_captured:bool}
impl DefaultsSnapshot{
 pub fn encode(&self)->String{format!("{V2}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",self.cpu0_governor,self.cpu4_governor,self.cpu0_max_freq,self.cpu4_max_freq,self.gpu_max_freq,self.gpu_governor,if self.gpu_governor_captured{"1"}else{"0"})}
 pub fn decode(raw:&str)->Option<Self>{let mut l=raw.lines();let first=l.next()?.trim();let (cpu0_governor,cpu4_governor):(String,String)=if first==V2{(l.next()?.trim().into(),l.next()?.trim().into())}else{(first.into(),first.into())};let cpu0_max_freq:String=l.next()?.trim().into();let cpu4_max_freq:String=l.next()?.trim().into();let gpu_max_freq:String=l.next()?.trim().into();let gpu_governor:String=l.next()?.trim().into();let gpu_governor_captured=match l.next()?.trim(){"1"=>true,"0"=>false,_=>return None};if l.next().is_some()||cpu0_governor.is_empty()||cpu4_governor.is_empty()||cpu0_max_freq.parse::<u64>().is_err()||cpu4_max_freq.parse::<u64>().is_err()||gpu_max_freq.parse::<u64>().is_err()||(gpu_governor_captured&&gpu_governor.is_empty()){return None;}Some(Self{cpu0_governor,cpu4_governor,cpu0_max_freq,cpu4_max_freq,gpu_max_freq,gpu_governor,gpu_governor_captured})}
}
static BASELINE:OnceLock<Mutex<DefaultsSnapshot>>=OnceLock::new();
static BASELINE_READY: AtomicBool = AtomicBool::new(false);
static PROFILE_READY: AtomicBool = AtomicBool::new(false);
fn baseline()-> &'static Mutex<DefaultsSnapshot>{BASELINE.get_or_init(||Mutex::new(DefaultsSnapshot{cpu0_governor:"schedutil".into(),cpu4_governor:"schedutil".into(),cpu0_max_freq:"2002000".into(),cpu4_max_freq:"2002000".into(),gpu_max_freq:"1001000".into(),gpu_governor:"Default".into(),gpu_governor_captured:false}))}
pub fn capture_current_as_default()->Option<DefaultsSnapshot>{let _g=lock_operation();let mut b=DefaultsSnapshot{cpu0_governor:read_sysfs(CPU0_GOV_PATH)?,cpu4_governor:read_sysfs(CPU4_GOV_PATH)?,cpu0_max_freq:read_sysfs(CPU0_MAX_FREQ_PATH)?,cpu4_max_freq:read_sysfs(CPU4_MAX_FREQ_PATH)?,gpu_max_freq:read_sysfs(GPU_MAX_FREQ_PATH)?,gpu_governor:"Default".into(),gpu_governor_captured:false};if b.cpu0_governor.is_empty()||b.cpu4_governor.is_empty()||b.cpu0_max_freq.parse::<u64>().is_err()||b.cpu4_max_freq.parse::<u64>().is_err()||b.gpu_max_freq.parse::<u64>().is_err(){return None;}if let Some(g)=read_sysfs(GPU_GOVERNOR_PATH).filter(|v|!v.is_empty()){b.gpu_governor=g;b.gpu_governor_captured=true;}*baseline().lock().unwrap_or_else(|p|p.into_inner())=b.clone();BASELINE_READY.store(true, Ordering::Release);PROFILE_READY.store(false, Ordering::Release);Some(b)}
pub fn load_default_snapshot(b:DefaultsSnapshot){let _g=lock_operation();*baseline().lock().unwrap_or_else(|p|p.into_inner())=b;BASELINE_READY.store(true, Ordering::Release);PROFILE_READY.store(false, Ordering::Release);}
pub fn clear_default_snapshot(){let _g=lock_operation();BASELINE_READY.store(false, Ordering::Release);PROFILE_READY.store(false, Ordering::Release);}
pub fn has_default_snapshot()->bool{BASELINE_READY.load(Ordering::Acquire)}
fn can_apply_profile(baseline_ready: bool, restored_ready: bool) -> bool { baseline_ready && restored_ready }
#[derive(Clone)]struct Write{label:&'static str,path:&'static str,value:String}
fn w(label:&'static str,path:&'static str,value:impl Into<String>)->Write{Write{label,path,value:value.into()}}
fn plan(p:Profile,b:&DefaultsSnapshot,little:&[u64],big:&[u64])->Result<Vec<Write>,Vec<String>>{let mut v=Vec::new();match p{Profile::Performance=>{if little.is_empty()||big.is_empty(){return Err(vec!["Không đọc được danh sách tần số CPU.".into()]);}v.extend([w("CPU nhỏ governor",CPU0_GOV_PATH,"performance"),w("CPU lớn governor",CPU4_GOV_PATH,"performance"),w("CPU nhỏ frequency",CPU0_MAX_FREQ_PATH,nearest_frequency(little,2_210_000)),w("CPU lớn frequency",CPU4_MAX_FREQ_PATH,nearest_frequency(big,2_210_000)),w("GPU governor",GPU_GOVERNOR_PATH,"Static"),w("GPU frequency",GPU_MAX_FREQ_PATH,"1196000")]);},Profile::Balanced=>{if big.is_empty(){return Err(vec!["Không đọc được tần số policy4.".into()]);}v.extend([w("CPU nhỏ governor",CPU0_GOV_PATH,"schedutil"),w("CPU lớn governor",CPU4_GOV_PATH,"schedutil"),w("CPU nhỏ frequency",CPU0_MAX_FREQ_PATH,b.cpu0_max_freq.clone()),w("CPU lớn frequency",CPU4_MAX_FREQ_PATH,nearest_frequency(big,2_106_000))]);if b.gpu_governor_captured{v.push(w("GPU governor",GPU_GOVERNOR_PATH,b.gpu_governor.clone()));}v.push(w("GPU frequency",GPU_MAX_FREQ_PATH,"1001000"));},Profile::BatterySaver=>{v.extend([w("CPU nhỏ governor",CPU0_GOV_PATH,"powersave"),w("CPU lớn governor",CPU4_GOV_PATH,"powersave"),w("CPU nhỏ frequency",CPU0_MAX_FREQ_PATH,b.cpu0_max_freq.clone()),w("CPU lớn frequency",CPU4_MAX_FREQ_PATH,b.cpu4_max_freq.clone())]);if b.gpu_governor_captured{v.push(w("GPU governor",GPU_GOVERNOR_PATH,b.gpu_governor.clone()));}v.push(w("GPU frequency",GPU_MAX_FREQ_PATH,b.gpu_max_freq.clone()));}}Ok(v)}
/// Snapshot every node first; rollback in reverse order if any write/read-back fails.
fn transact(writes:&[Write])->Vec<String>{let mut old=Vec::with_capacity(writes.len());for x in writes{match read_sysfs(x.path){Some(v)if !v.is_empty()=>old.push(v),_=>return vec![format!("{}: không đọc được giá trị ban đầu",x.label)]}}for(i,x)in writes.iter().enumerate(){if write_sysfs_verified(x.path,&x.value){continue;}let mut errors=vec![format!("{}: ghi/đọc kiểm chứng thất bại",x.label)];for j in(0..=i).rev(){if !write_sysfs_verified(writes[j].path,&old[j]){errors.push(format!("{}: rollback thất bại",writes[j].label));}}return errors;}Vec::new()}
pub fn apply_profile(p:Profile)->Vec<String>{let _g=lock_operation();if !can_apply_profile(has_default_snapshot(),PROFILE_READY.load(Ordering::Acquire)){return vec!["Cấu hình kernel ban đầu chưa được khôi phục xong; hãy thử lại sau.".into()];}let b=baseline().lock().unwrap_or_else(|e|e.into_inner()).clone();let little=available_frequencies(CPU0_MAX_FREQ_PATH);let big=available_frequencies(CPU4_MAX_FREQ_PATH);let writes=match plan(p,&b,&little,&big){Ok(x)=>x,Err(e)=>return e};let errors=transact(&writes);if errors.is_empty(){set_active(p);}errors}
pub fn restore_defaults()->bool{let _g=lock_operation();if !has_default_snapshot(){return false;}let b=baseline().lock().unwrap_or_else(|e|e.into_inner()).clone();let mut writes=vec![w("CPU0 governor",CPU0_GOV_PATH,b.cpu0_governor),w("CPU4 governor",CPU4_GOV_PATH,b.cpu4_governor),w("CPU0 frequency",CPU0_MAX_FREQ_PATH,b.cpu0_max_freq),w("CPU4 frequency",CPU4_MAX_FREQ_PATH,b.cpu4_max_freq),w("GPU frequency",GPU_MAX_FREQ_PATH,b.gpu_max_freq)];if b.gpu_governor_captured{writes.push(w("GPU governor",GPU_GOVERNOR_PATH,b.gpu_governor));}let ok=transact(&writes).is_empty();if ok{set_active(Profile::Balanced);PROFILE_READY.store(true, Ordering::Release);}ok}
#[cfg(test)]mod tests{use super::*;fn sample()->DefaultsSnapshot{DefaultsSnapshot{cpu0_governor:"schedutil".into(),cpu4_governor:"performance".into(),cpu0_max_freq:"1600000".into(),cpu4_max_freq:"2210000".into(),gpu_max_freq:"1001000".into(),gpu_governor:"Default".into(),gpu_governor_captured:true}}
#[test]fn v2_round_trip_preserves_cluster_governors(){let s=sample();assert_eq!(DefaultsSnapshot::decode(&s.encode()),Some(s));}
#[test]fn legacy_snapshot_still_decodes(){let s=DefaultsSnapshot::decode("schedutil\n1600000\n2210000\n1001000\nDefault\n1").unwrap();assert_eq!(s.cpu0_governor,"schedutil");assert_eq!(s.cpu4_governor,"schedutil");}
#[test]fn malformed_snapshot_is_rejected(){assert!(DefaultsSnapshot::decode("").is_none());assert!(DefaultsSnapshot::decode("schedutil\nnope\n2210000\n1001000\nDefault\n1").is_none());}
#[test]fn performance_plan_keeps_existing_targets(){let s=sample();let p=plan(Profile::Performance,&s,&[130000,2210000],&[130000,2210000]).unwrap();assert!(p.iter().any(|x|x.path==GPU_MAX_FREQ_PATH&&x.value=="1196000"));assert!(p.iter().any(|x|x.path==GPU_GOVERNOR_PATH&&x.value=="Static"));}
#[test]fn performance_requires_frequency_tables(){assert!(plan(Profile::Performance,&sample(),&[],&[2210000]).is_err());}}

#[cfg(test)]
mod readiness_tests {
    use super::can_apply_profile;

    #[test]
    fn profile_changes_require_a_captured_and_restored_baseline() {
        assert!(!can_apply_profile(false, false));
        assert!(!can_apply_profile(true, false));
        assert!(!can_apply_profile(false, true));
        assert!(can_apply_profile(true, true));
    }
}
