using System.Diagnostics;
using System.Text.Json;

namespace DrmBuildManager;

internal static partial class Program
{
    private static async Task<int> SupervisorSelftestAsync(Dictionary<string,string?> options)
    {
        EnsureOnly(options);
        if (!OperatingSystem.IsWindows())
            throw new ProfileException("DBM501","Windows is required for supervisor acceptance.",Blocked);
        var host=Environment.ProcessPath ?? throw new InvalidOperationException("No process path");
        var dll=Path.Combine(AppContext.BaseDirectory,"DrmBuildManager.dll");
        var prefix=Path.GetFileNameWithoutExtension(host).Equals("dotnet",StringComparison.OrdinalIgnoreCase)
            ? new [] {dll} : Array.Empty<string>();
        var root=Path.Combine(Path.GetTempPath(),"drmbuildmanager-supervisor-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try {
            var args=prefix.Concat(new[]{"fixture","--json","--message","quoted value with spaces \"A\""}).ToArray();
            var pass=await WindowsSupervisor.RunAsync(host,args,root,Path.Combine(root,"pass.out"),Path.Combine(root,"pass.err"),TimeSpan.FromSeconds(15));
            if(pass.ExitCode!=0 || pass.TimedOut || pass.Cancelled)
                throw new ProfileException("DBM502","Job Object subprocess returned nonzero.",Failed);
            using(var doc=JsonDocument.Parse(await File.ReadAllTextAsync(pass.Stdout)))
                if(doc.RootElement.GetProperty("message").GetString()!="quoted value with spaces \"A\"")
                    throw new ProfileException("DBM503","Quoted argv was corrupted.",Failed);

            var delayed=prefix.Concat(new[]{"fixture","--json","--delay","2500"}).ToArray();
            var timeout=await WindowsSupervisor.RunAsync(host,delayed,root,Path.Combine(root,"timeout.out"),Path.Combine(root,"timeout.err"),TimeSpan.FromMilliseconds(200));
            if(!timeout.TimedOut || timeout.Cancelled)
                throw new ProfileException("DBM504","Timed-out child was not acknowledged.",Failed);
            WriteJson(new { schema_version=1,command="supervisor-selftest",status="PASS",state="SUCCESS",
                tests=new[]{"child_assign_and_exit","argument_quoting","timeout_termination"},
                acceptance=new {process_supervisor="PASS",build="NOT RUN",product="NOT RUN"} });
            return 0;
        } finally {
            // Temp fixture does not contain user data; failed test logs are retained for investigation.
            // No implicit recursive deletion.
        }
    }

    private static async Task<int> FixtureAsync(Dictionary<string,string?> options)
    {
        EnsureOnly(options,"--message","--delay");
        var message=options.GetValueOrDefault("--message") ?? "fixture";
        var delayText=options.GetValueOrDefault("--delay");
        if(delayText is not null) {
            if(!int.TryParse(delayText,out var delay) || delay<0 || delay>30000)
                throw new ProfileException("DBM505","Invalid fixture delay.",InvalidInput);
            await Task.Delay(delay);
        }
        WriteJson(new { fixture=true,message });
        return 0;
    }
}
