// Standalone Windows Forms target and cross-process UIA client. No desktop tree walk.
using System;
using System.Drawing;
using System.Windows.Forms;
using System.Windows.Automation;
using System.Runtime.InteropServices;
using System.Diagnostics;
using System.Threading;
using System.Linq;
using System.Text;

class Fixture {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr mode);
    [DllImport("user32.dll")] static extern bool SetWindowDisplayAffinity(IntPtr window,uint affinity);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out int pid);
    [DllImport("user32.dll")] static extern int GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int metric);
    static void Uia(string[] args) {
        int pid;
        IntPtr hwnd = new IntPtr(long.Parse(args[1]));
        GetWindowThreadProcessId(hwnd,out pid);
        if(pid!=int.Parse(args[2]) || pid==0) throw new Exception("stale window");
        var root=AutomationElement.FromHandle(hwnd);
        var all=root.FindAll(TreeScope.Descendants,Condition.TrueCondition).Cast<AutomationElement>().ToArray();
        var edits=all.Where(x=>x.Current.ControlType==ControlType.Edit).ToArray();
        var buttons=all.Where(x=>x.Current.ControlType==ControlType.Button && x.Current.Name=="Probe OK").ToArray();
        var edit=edits.FirstOrDefault(x=>!x.Current.IsPassword);
        var button=buttons.FirstOrDefault();
        Console.WriteLine("nodes={0} edit={1} password={2} button={3} foreground={4}",all.Length,edits.Length,edits.Count(x=>x.Current.IsPassword),buttons.Length,GetForegroundWindow()==hwnd);
        object p;
        if(edit!=null && edit.TryGetCurrentPattern(ValuePattern.Pattern,out p)) {
            var value=(ValuePattern)p;
            if(args[3]=="write") value.SetValue("UIA-\u4e2d\u6587");
            Console.WriteLine("valuePattern=True readback={0}",value.Current.Value=="UIA-\u4e2d\u6587");
        }
        if(button!=null && button.TryGetCurrentPattern(InvokePattern.Pattern,out p)) {
            var b=button.Current.BoundingRectangle;
            Console.WriteLine("invoke=True center={0},{1}",(int)(b.Left+b.Width/2),(int)(b.Top+b.Height/2));
            if(args[3]=="write") ((InvokePattern)p).Invoke();
        }
        Console.WriteLine("foregroundAfter={0}",GetForegroundWindow()==hwnd);
    }
    static Form Window(int x,int y,Color color) {
        return new Form {Text="Astrion synthetic probe",StartPosition=FormStartPosition.Manual,
            Location=new Point(x,y), ClientSize=new Size(500,320), BackColor=color, AutoScaleMode=AutoScaleMode.None};
    }
    [STAThread] static void Main(string[] args) {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        if(args.Length>0) { Uia(args); return; }
        Application.EnableVisualStyles();
        var area=Screen.PrimaryScreen.WorkingArea;
        int x=area.Left+90,y=area.Top+80;
        var target=Window(x,y,Color.FromArgb(17,119,187));
        var cover=Window(x+540,y,Color.FromArgb(221,51,68));
        var edit=new TextBox {Name="editor",Location=new Point(20,20),Width=270,Text="seed"};
        var pass=new TextBox {Name="secret",Location=new Point(310,20),Width=160,UseSystemPasswordChar=true};
        var button=new Button {Name="ok",Text="Probe OK",Bounds=new Rectangle(20,64,128,40),UseVisualStyleBackColor=true};
        var marker=new Label {Text="WINDOW 4729  中文测试", Font=new Font("Microsoft YaHei",24),BackColor=Color.White,ForeColor=Color.Black,Bounds=new Rectangle(18,128,465,65)};
        target.Controls.AddRange(new Control[]{edit,pass,button,marker});
        int presses=0,wheel=0,drag=0,menus=0,chosen=0,down=0,coverWheel=0;
        button.Click+=delegate {presses++;};
        cover.MouseWheel+=(s,e)=>coverWheel+=e.Delta;
        target.MouseWheel+=(s,e)=>wheel+=e.Delta;
        target.MouseDown+=(s,e)=> {if(e.Button==MouseButtons.Left){down=e.X;target.Capture=true;}};
        target.MouseUp+=(s,e)=> {if(e.Button==MouseButtons.Left){drag=e.X-down;target.Capture=false;}};
        var menu=new ContextMenu();
        menu.MenuItems.Add("Probe command",delegate {chosen++;});
        menu.Popup+=delegate {menus++;};
        target.ContextMenu=menu;
        target.Shown+=delegate {
            cover.Show();
            Console.WriteLine("{0} {1} {2} {3} {4} {5} {6}",target.Handle,cover.Handle,edit.Handle,button.Handle,GetDpiForWindow(target.Handle),Screen.AllScreens.Length,GetSystemMetrics(0x1000));
            var pipe=new Thread(delegate() {
                try {
                    string line;
                    while((line=Console.ReadLine())!=null) {
                        string op=line;
                        target.Invoke((Action)delegate {
                            string reply="ok";
                            switch(op) {
                                case "target": target.Activate();edit.Focus();break;
                                case "cover": cover.Bounds=target.Bounds;cover.Activate();break;
                                case "side": cover.Location=new Point(x+540,y);cover.Activate();break;
                                case "exclude": reply=SetWindowDisplayAffinity(cover.Handle,0x11).ToString();break;
                                case "include": reply=SetWindowDisplayAffinity(cover.Handle,0).ToString();break;
                                case "min": target.WindowState=FormWindowState.Minimized;break;
                                case "restore": target.WindowState=FormWindowState.Normal;target.Activate();break;
                                case "move": target.Bounds=new Rectangle(x+72,y+57,584,409);break;
                                case "closeCover": cover.Close();break;
                                case "wheel": reply=String.Join(" ",wheel,coverWheel);break;
                                case "state": reply=String.Join(" ",presses,wheel,drag,menus,chosen,edit.SelectionLength,Convert.ToBase64String(Encoding.Unicode.GetBytes(edit.Text)));break;
                                case "quit": target.Close();break;
                                default: throw new ArgumentException(op);
                            }
                            Console.WriteLine(reply);
                        });
                        if(op=="quit") break;
                    }
                } finally { if(!target.IsDisposed) target.BeginInvoke((Action)delegate {target.Close();}); }
            });
            pipe.IsBackground=true;pipe.Start();
        };
        var timer=new System.Windows.Forms.Timer {Interval=60000};timer.Tick+=delegate{target.Close();};timer.Start();
        Application.Run(target);
    }
}
