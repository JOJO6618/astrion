using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

class DesktopFixture {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern bool SetWindowDisplayAffinity(IntPtr hwnd, uint mode);
    static Form Surface(Rectangle bounds, Color color) {
        return new Form { Text="Astrion desktop lab", FormBorderStyle=FormBorderStyle.None,
            StartPosition=FormStartPosition.Manual, Bounds=bounds, BackColor=color, TopMost=true,
            ShowInTaskbar=false, KeyPreview=true, AutoScaleMode=AutoScaleMode.None };
    }
    [STAThread] static void Main() {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        var main=Surface(Screen.PrimaryScreen.Bounds,Color.FromArgb(25,69,111));
        var cover=Surface(new Rectangle(500,340,240,160),Color.FromArgb(221,51,68));
        var edit=new TextBox { Bounds=new Rectangle(48,112,240,32), Name="LabEditor" };
        var hit=new Button { Bounds=new Rectangle(520,360,160,80), Text="Test A", Name="LabA" };
        var other=new Button { Bounds=new Rectangle(20,20,160,80), Text="Test B" };
        main.Controls.AddRange(new Control[]{edit,hit,new Label { Text="Astrion desktop test     /     Esc to stop", AutoSize=true,
            ForeColor=Color.White, Location=new Point(48,48), Font=new Font("Segoe UI",16) }});
        cover.Controls.Add(other);
        int a=0,b=0,wa=0,wb=0,x=0,y=0,dx=0,wx=0,downs=0;
        hit.Click+=delegate { a++; };
        other.Click+=delegate { b++; };
        main.MouseDown+=(s,e)=>{ x=e.X; y=e.Y; downs++; main.Capture=true; };
        main.MouseUp+=(s,e)=>{ dx=e.X-x; main.Capture=false; };
        main.MouseWheel+=(s,e)=>{ wa+=e.Delta;wx=e.X; };
        cover.MouseWheel+=(s,e)=>{ wb+=e.Delta;wx=e.X+cover.Left; };
        foreach(var form in new[]{main,cover}) form.KeyDown+=(s,e)=>{ if(e.KeyCode==Keys.Escape) main.Close(); };
        var tick=new System.Windows.Forms.Timer { Interval=25 };
        tick.Tick+=delegate { hit.Left=hit.Left==520 ? 640 : 520; };
        main.Shown+=delegate {
            var coverHandle=cover.Handle;
            var buttonHandle=other.Handle;
            main.Activate(); edit.Focus();
            Console.WriteLine("{0} {1} {2} {3} {4}",main.Handle,coverHandle,hit.Handle,buttonHandle,edit.Handle);
            var pipe=new Thread(delegate() {
                try {
                    string op;
                    while((op=Console.ReadLine())!=null && op!="quit") {
                        main.Invoke((Action)delegate {
                            string reply="ok";
                            switch(op) {
                                case "animate": tick.Start();break;
                                case "cover": cover.Show(main); cover.Activate();break;
                                case "hide": cover.Hide();main.Activate();break;
                                case "focus": main.Activate();edit.Focus();break;
                                case "exclude": reply=SetWindowDisplayAffinity(cover.Handle,0x11).ToString();break;
                                case "include": reply=SetWindowDisplayAffinity(cover.Handle,0).ToString();break;
                                case "state": reply=String.Join(" ",a,b,wa,wb,x,y,dx,wx,downs,edit.Focused?1:0,edit.Text=="7"?1:0);break;
                                default: throw new ArgumentException(op);
                            }
                            Console.WriteLine(reply);
                        });
                    }
                } catch(InvalidOperationException) {} finally {
                    if(main.IsHandleCreated) main.BeginInvoke((Action)delegate { main.Close(); });
                }
            });
            pipe.IsBackground=true;pipe.Start();
        };
        var timer=new System.Windows.Forms.Timer { Interval=30000 };
        timer.Tick+=delegate {main.Close();}; timer.Start();
        Application.Run(main);
    }
}
