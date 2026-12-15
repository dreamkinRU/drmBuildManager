using System.Diagnostics;
using System.Text.Json;

namespace DrmBuildManager;

internal static partial class Program
{
    // Initial bounded Git supervisor. Build execution remains disabled until
    // Windows Job Object ownership and executable resolution are implemented.
    private static async Task<string> Git(string cwd, params string[] args)
    {
        using var process = new Process();
        process.StartInfo = new ProcessStartInfo {
            FileName = "git", WorkingDirectory = cwd, UseShellExecute = false,
            RedirectStandardOutput = true, RedirectStandardError = true, CreateNoWindow = true
        };
        foreach (var arg in args) process.StartInfo.ArgumentList.Add(arg);
        process.StartInfo.Environment["GIT_TERMINAL_PROMPT"] = "0";
        if (!process.Start()) throw new ProfileException("DBM301", "Git failed to start.", Blocked);
        var stdout = ReadBoundedAsync(process.StandardOutput, 65536);
        var stderr = ReadBoundedAsync(process.StandardError, 65536);
        using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(5));
        try {
            await process.WaitForExitAsync(timeout.Token);
            await Task.WhenAll(stdout, stderr).WaitAsync(timeout.Token);
        } catch (OperationCanceledException) {
            try { if (!process.HasExited) process.Kill(true); } catch (InvalidOperationException) { }
            throw new ProfileException("DBM302", "Git timeout; process-tree termination not certified.", Failed);
        }
        if (process.ExitCode != 0) throw new ProfileException("DBM303", "Git command failed, exit " + process.ExitCode, Failed);
        return (await stdout).Trim();
    }

    private static async Task<int> UpdateSource(Dictionary<string,string?> options)
    {
        EnsureOnly(options, "--root", "--workspace", "--project", "--ref");
        if (Required(options,"--project") != "drmllmstudio")
            throw new ProfileException("DBM304","Unregistered project.", InvalidInput);
        var sha = Required(options,"--ref");
        var root = ResolveRoot(options.GetValueOrDefault("--root"));
        using var profile = JsonDocument.Parse(File.ReadAllBytes(Path.Combine(root,"profiles","drmllmstudio","profile.json")));
        ValidateProfile(profile.RootElement);
        if (sha != profile.RootElement.GetProperty("sourceSha").GetString())
            throw new ProfileException("DBM305","Ref differs from pinned profile.", Blocked);
        var workspace = Path.GetFullPath(Required(options,"--workspace"));
        if (!Directory.Exists(workspace) || !Directory.Exists(Path.Combine(workspace,".git")))
            throw new ProfileException("DBM306","Existing dedicated Git clone required.", Blocked);
        for (DirectoryInfo? d = new(workspace); d != null; d = d.Parent)
            if ((d.Attributes & FileAttributes.ReparsePoint) != 0)
                throw new ProfileException("DBM307","Reparse workspace path rejected.", Blocked);
        if ((File.GetAttributes(Path.Combine(workspace,".git")) & FileAttributes.ReparsePoint) != 0)
            throw new ProfileException("DBM311","Reparse Git directory rejected.", Blocked);
        var top = await Git(workspace,"rev-parse","--show-toplevel");
        if (!string.Equals(Path.GetFullPath(top),workspace.TrimEnd(Path.DirectorySeparatorChar),StringComparison.OrdinalIgnoreCase))
            throw new ProfileException("DBM312","Workspace must be repository root.", Blocked);
        var origin = await Git(workspace,"remote","get-url","origin");
        if (origin != "https://github.com/dreamkinRU/drmLLMstudio.git")
            throw new ProfileException("DBM308","Unexpected origin.", Blocked);
        using var lease = new FileStream(Path.Combine(workspace,".git","drmbuildmanager.lock"),FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None);
        if ((await Git(workspace,"status","--porcelain","--untracked-files=all")).Length != 0)
            throw new ProfileException("DBM309","Dirty workspace.", Blocked);
        var hooks = Path.Combine(workspace,".git","dbm-disabled-hooks");
        if (Directory.Exists(hooks) || File.Exists(hooks)) throw new ProfileException("DBM313","Disabled hooks path already exists.", Blocked);
        await Git(workspace,"-c","core.hooksPath="+hooks,"fetch","--no-tags","origin",sha);
        await Git(workspace,"-c","core.hooksPath="+hooks,"checkout","--detach",sha);
        var actual = await Git(workspace,"rev-parse","HEAD");
        if (actual != sha) throw new ProfileException("DBM310","Checkout SHA mismatch.", Failed);
        WriteJson(new { schema_version=1, command="update", status="PASS", state="SUCCESS", source=new { sha=actual, repository="dreamkinRU/drmLLMstudio" }, workspace, acceptance=new { build="NOT RUN", product="NOT RUN" } });
        return 0;
    }
}
