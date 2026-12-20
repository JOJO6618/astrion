using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;
using System.Runtime.InteropServices;

class Overlay : Form {
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams {
        get {
            var p = base.CreateParams;
            p.ExStyle |= 0x08080020; // NOACTIVATE, LAYERED, TRANSPARENT
            return p;
        }
    }
}

class Fixture {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr mode);
    [STAThread] static void Main() {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        var root = AppDomain.CurrentDomain.BaseDirectory;
        var screen = Screen.PrimaryScreen.Bounds;
        var main = new Form {
            Text = "Astrion overlay test", TopMost = true, FormBorderStyle = FormBorderStyle.None,
            StartPosition = FormStartPosition.Manual, Bounds = screen, BackColor = Color.SteelBlue,
            ShowInTaskbar = false, KeyPreview = true, AutoScaleMode = AutoScaleMode.None
        };
        var timer = new Timer { Interval = 100 };
        var end = DateTime.UtcNow.AddSeconds(25);
        int clicks = 0;
        main.MouseDown += (s,e) => File.AppendAllText(Path.Combine(root, "received.txt"), e.X+","+e.Y+" ");
        main.MouseDoubleClick += (s, e) => {
            if (e.Button == MouseButtons.Left && Math.Abs(e.X-37) < 3 && Math.Abs(e.Y-815) < 3)
                File.WriteAllText(Path.Combine(root, "double.txt"), (++clicks).ToString());
        };
        main.KeyDown += (s,e) => { if (e.KeyCode == Keys.Escape) main.Close(); };
        main.Shown += delegate {
            main.Activate();
            for (int i = 0; i < 2; i++) {
                var layer = new Overlay {
                    Text = "Test overlay " + i, StartPosition = FormStartPosition.Manual,
                    Bounds = screen, TopMost = true, FormBorderStyle = FormBorderStyle.None,
                    ShowInTaskbar = false, Opacity = 0.03
                };
                layer.Show(main);
            }
            timer.Tick += delegate {
                if (File.Exists(Path.Combine(root, "stop")) || DateTime.UtcNow > end) main.Close();
            };
            timer.Start();
        };
        Application.Run(main);
    }
}
