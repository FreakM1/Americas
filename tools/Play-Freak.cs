// Play-Freak.exe: tiny launcher. Starts Play-Freak.cmd (no console window of its own) and passes its arguments on.
// Built by Install-Freakshow.ps1 from this source file (no binaries are stored in the repository).
using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Windows.Forms;

static class PlayFreak
{
    [STAThread]
    static int Main(string[] args)
    {
        string dir = AppDomain.CurrentDomain.BaseDirectory;
        string cmd = Path.Combine(dir, "Play-Freak.cmd");
        if (!File.Exists(cmd)) cmd = Path.Combine(dir, "freakshow", "Play-Freak.cmd");
        if (!File.Exists(cmd))
        {
            MessageBox.Show("Play-Freak.cmd was not found next to this program or in a 'freakshow' folder.",
                "Freakshow", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 2;
        }
        var extra = new StringBuilder();
        foreach (string a in args)
            if (a == "config" || a == "/config") extra.Append(' ').Append(a);
        var psi = new ProcessStartInfo("cmd.exe");
        psi.Arguments = "/c \"\"" + cmd + "\"" + extra + "\"";
        psi.WorkingDirectory = Path.GetDirectoryName(cmd);
        psi.UseShellExecute = false;
        psi.CreateNoWindow = true;
        Process.Start(psi);
        return 0;
    }
}