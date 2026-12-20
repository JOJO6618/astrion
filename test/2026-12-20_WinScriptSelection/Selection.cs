using System;
using System.Drawing;
using System.Threading;
using System.Windows.Forms;

class SelectionFixture {
    [STAThread] static void Main() {
        var form = new Form { Text="Astrion selection fixture", ClientSize=new Size(500,360),
            StartPosition=FormStartPosition.CenterScreen, AutoScaleMode=AutoScaleMode.None, KeyPreview=true };
        const string value = "\u4e2d\ud83d\ude80 test test";
        var editor = new TextBox { Name="plain", AccessibleName="Fixture Plain", Bounds=new Rectangle(18,18,440,28), Text=value };
        var rich = new RichTextBox { Name="rich", AccessibleName="Fixture Rich", Bounds=new Rectangle(18,60,440,80), Text=value };
        var secret = new TextBox { Name="secret", AccessibleName="Fixture Protected", Bounds=new Rectangle(18,160,440,28), UseSystemPasswordChar=true };
        var wpf = new System.Windows.Controls.TextBox { Name="wpf", Text=value };
        System.Windows.Automation.AutomationProperties.SetName(wpf, "Fixture WPF");
        var host = new System.Windows.Forms.Integration.ElementHost { Bounds=new Rectangle(18,205,440,32), Child=wpf };
        const string lines = "abc\n" + value;
        var multi = new RichTextBox { Name="multi", AccessibleName="Fixture Lines", Bounds=new Rectangle(18,255,440,80), Text=lines };
        form.Controls.AddRange(new Control[]{editor,rich,secret,host,multi});
        form.KeyDown+=(s,e)=>{if(e.KeyCode==Keys.Escape) form.Close();};
        // Publish the fixture only after Windows has actually activated the form.
        var ready = new System.Windows.Forms.Timer {Interval=100};
        form.Shown+=delegate { form.Activate(); ready.Start(); };
        ready.Tick+=delegate {
            if (Form.ActiveForm!=form) return;
            ready.Stop();
            editor.Focus(); editor.Select(0,0);
            Console.WriteLine(form.Handle);
            new Thread(()=>{
                try {
                    string line;
                    while((line=Console.ReadLine())!=null && line!="quit") {
                        form.Invoke(new Action(()=>{
                            if (line=="wpf") {
                                Console.WriteLine("{0} {1} {2}", wpf.SelectionStart, wpf.SelectionLength, wpf.Text==value ? 1 : 0);
                                return;
                            }
                            var box = line=="multi" ? multi : line=="rich" ? (TextBoxBase)rich : editor;
                            Console.WriteLine("{0} {1} {2}", box.SelectionStart, box.SelectionLength, box.Text==(line=="multi" ? lines : value) ? 1 : 0);
                        }));
                    }
                    form.BeginInvoke(new Action(form.Close));
                } catch(InvalidOperationException) {}
            }) { IsBackground=true }.Start();
        };
        var timer = new System.Windows.Forms.Timer {Interval=45000};
        timer.Tick+=delegate {form.Close();};timer.Start();
        Application.Run(form);
    }
}
