using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

class Hover {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr mode);
    [STAThread] static void Main() {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        var form = new Form { Text="Astrion Hover Test", FormBorderStyle=FormBorderStyle.None,
            StartPosition=FormStartPosition.Manual, Bounds=Screen.PrimaryScreen.Bounds,
            AutoScaleMode=AutoScaleMode.None, TopMost=true, KeyPreview=true, BackColor=Color.SteelBlue };
        var zone = new Button { Text="Hover only", AccessibleName="Hover only", Bounds=new Rectangle(540,320,200,120) };
        var menu = new Label { Text="Hover menu open", Location=new Point(540,450), AutoSize=true,
            ForeColor=Color.White, Visible=false };
        form.Controls.AddRange(new Control[] { zone, menu, new Label { Text="Astrion pointer test    Esc to stop", AutoSize=true,
            Location=new Point(40,40), ForeColor=Color.White, Font=new Font("Segoe UI",16) } });
        var cover = new Form { Text="Astrion foreground test", FormBorderStyle=FormBorderStyle.None,
            StartPosition=FormStartPosition.Manual, Bounds=Screen.PrimaryScreen.Bounds,
            AutoScaleMode=AutoScaleMode.None, TopMost=true, BackColor=Color.MidnightBlue, KeyPreview=true };
        cover.Controls.Add(new Label { Text="Background hover test    Esc to stop", AutoSize=true,
            Location=new Point(40,40), ForeColor=Color.White, Font=new Font("Segoe UI",16) });
        cover.KeyDown += (s,e) => { if(e.KeyCode==Keys.Escape) form.Close(); };
        int moves=0, downs=0, lastX=0, lastY=0, arrivals=0, opened=0;
        var dwell = new System.Windows.Forms.Timer { Interval=160 };
        dwell.Tick += delegate { dwell.Stop(); opened++; menu.Visible=true; };
        zone.MouseMove += (s,e) => { arrivals++; moves++; lastX=e.X+zone.Left; lastY=e.Y+zone.Top; dwell.Stop(); dwell.Start(); };
        form.MouseMove += (s,e) => { moves++; lastX=e.X; lastY=e.Y; dwell.Stop(); menu.Visible=false; };
        foreach (Control item in form.Controls) item.MouseDown += delegate { downs++; };
        form.MouseDown += delegate { downs++; };
        form.KeyDown += (s,e) => { if(e.KeyCode==Keys.Escape) form.Close(); };
        form.Shown += delegate {
            form.Activate();
            Console.WriteLine(form.Handle);
            new Thread(() => {
                try {
                    string op;
                    while ((op=Console.ReadLine())!=null && op!="quit") {
                        form.Invoke(new Action(() => {
                            if(op=="cover") { cover.Show(form); cover.Activate(); }
                            if(op=="uncover") { cover.Hide(); form.Activate(); }
                            if(op=="reset") { moves=0; arrivals=opened=0; menu.Visible=false; dwell.Stop(); }
                            Point p=Cursor.Position;
                            Console.WriteLine("{0} {1} {2} {3} {4} {5} {6} {7} {8}", moves, downs, lastX, lastY, menu.Visible?1:0, p.X,p.Y,arrivals,opened);
                        }));
                    }
                    form.BeginInvoke(new Action(form.Close));
                } catch (InvalidOperationException) { }
            }) { IsBackground=true }.Start();
        };
        var timer = new System.Windows.Forms.Timer { Interval=45000 };
        timer.Tick += delegate { form.Close(); }; timer.Start();
        Application.Run(form);
    }
}
