using System.Diagnostics;
using System.Text.Json;

namespace DrmBuildManager;

internal static partial class Program
{
    // Git is supervised by the same Job Object as build commands.
    // Logs stay inside .git and are not an untracked working-tree change.
    private static async Task<string> Git(string cwd, params string[] args)
    {
        if (!OperatingSystem.IsWindows())
            throw new ProfileException("DBM301","Windows Job Object is required for Git.",Blocked);
        var git = ResolveTrustedExecutable("git");
        var logs = Path.Combine(cwd,".git","dbm-git-logs");
        Directory.CreateDirectory(logs);
        var name = Guid.NewGuid().ToString("N");
        var stdout = Path.Combine(logs,name+".out");
        var stderr = Path.Combine(logs,name+".err");
        var result = await WindowsSupervisor.RunAsync(git,args,cwd,stdout,stderr,TimeSpan.FromMinutes(5),
            overrides:new Dictionary<string,string> { ["GIT_TERMINAL_PROMPT"]="0" });
        if (result.TimedOut || result.Cancelled || result.ExitCode != 0)
            throw new ProfileException("DBM303","Git failed; exit="+result.ExitCode+"; stderr log="+stderr,Failed);
        if(new FileInfo(stdout).Length>65536)
            throw new ProfileException("DBM314","Git stdout limit exceeded; log="+stdout,Blocked);
        return (await File.ReadAllTextAsync(stdout)).Trim();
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
