// Independent x64 Windows ABI check. Require the synthetic editor to own keyboard focus.
use std::time::Duration;
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Input { kind: u32, pad: u32, a: u32, b: u32, c: u32, d: u32, e: u64, f: u64 }
#[repr(C)]
#[derive(Default)]
struct ThreadInfo { size:u32, flags:u32, active:usize, focus:usize, rest:[usize;6] }
#[repr(C)]
#[derive(Default)]
struct Point { x:i32, y:i32 }
#[link(name="user32")]
extern "system" {
    fn GetForegroundWindow()->usize;
    fn GetWindowThreadProcessId(w:usize,pid:*mut u32)->u32;
    fn GetGUIThreadInfo(thread:u32,info:*mut ThreadInfo)->i32;
    fn GetAsyncKeyState(vk:i32)->i16;
    fn SendInput(n:u32,input:*const Input,size:i32)->u32;
    fn GetCursorPos(p:*mut Point)->i32;
    fn SetCursorPos(x:i32,y:i32)->i32;
    fn ClientToScreen(w:usize,p:*mut Point)->i32;
    fn WindowFromPoint(p:Point)->usize;
    fn GetSystemMetrics(k:i32)->i32;
    fn SetProcessDpiAwarenessContext(mode:isize)->i32;
}
fn main() {
    let ids:Vec<usize>=std::env::args().skip(1).map(|s|s.parse().unwrap()).collect();
    let (h,edit,pid)=(ids[0],ids[1],ids[2] as u32);
    let size=std::mem::size_of::<Input>() as i32;
    assert_eq!(size,40);
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        let ok=|| {
            let mut id=0;
            let tid=GetWindowThreadProcessId(h,&mut id);
            let mut info=ThreadInfo {size:std::mem::size_of::<ThreadInfo>() as u32,..Default::default()};
            tid!=0 && id==pid && GetForegroundWindow()==h && GetGUIThreadInfo(tid,&mut info)!=0
                && info.focus==edit && [1,2,16,17,18,91,92].iter().all(|&k|GetAsyncKeyState(k)>=0)
        };
        let deadline=std::time::Instant::now()+Duration::from_secs(3);
        while !ok() && std::time::Instant::now()<deadline {std::thread::sleep(Duration::from_millis(25));}
        if !ok() {
            let mut id=0;
            let tid=GetWindowThreadProcessId(h,&mut id);
            let mut i=ThreadInfo{size:72,..Default::default()};
            let status=GetGUIThreadInfo(tid,&mut i);
            println!("inactive owner={} foreground={} focus={} gui={}",id==pid,GetForegroundWindow()==h,i.focus==edit,status);
            return;
        }
        let mut old=Point::default();
        let mut dst=Point{x:125,y:248};
        assert_ne!(GetCursorPos(&mut old),0);
        assert_ne!(ClientToScreen(h,&mut dst),0);
        let down=Input{kind:1,a:0x4e2d<<16,b:4,..Default::default()};
        let keys=[down,Input{b:6,..down}];
        let accepted=SendInput(2,keys.as_ptr(),size);
        std::thread::sleep(Duration::from_millis(180));
        if !ok() || WindowFromPoint(Point{x:dst.x,y:dst.y})!=h {println!("focus_changed");return;}
        let norm=|v:i32,i| (((v as f64+0.5)*65536.0)/GetSystemMetrics(i) as f64) as u32;
        let movement=Input{a:norm(dst.x,0),b:norm(dst.y,1),d:0x8001,..Default::default()};
        let moved=SendInput(1,&movement,size);
        std::thread::sleep(Duration::from_millis(150));
        let mut now=Point::default();
        assert_ne!(GetCursorPos(&mut now),0);
        let reached=now.x==dst.x && now.y==dst.y;
        if reached && ok() {SetCursorPos(old.x,old.y);}
        println!("keys={} move={} reached={}",accepted,moved,reached);
    }
}
