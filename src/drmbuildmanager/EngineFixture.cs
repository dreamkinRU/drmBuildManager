using System.Security.Cryptography;

namespace DrmBuildManager;

internal static partial class Program
{
    private static async Task<int> EngineSelftestAsync(Dictionary<string,string?> options)
    {
        EnsureOnly(options);
        if (!OperatingSystem.IsWindows())
            throw new ProfileException("DBM601","Windows required for engine compilation test.",Blocked);
        var root=Path.Combine(Path.GetTempPath(),"drmbuildmanager-engine-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        var project=Path.Combine(root,"Fixture.csproj");
        await File.WriteAllTextAsync(project,
            "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0</TargetFramework></PropertyGroup></Project>");
        await File.WriteAllTextAsync(Path.Combine(root,"Program.cs"),
            "using System; Console.WriteLine(\"DBM_FIXTURE_ACCEPTED\");");
        var compiler=ResolveTrustedExecutable("dotnet");
        var output=Path.Combine(root,"output");
        var build=await WindowsSupervisor.RunAsync(compiler,
            new[]{"build",project,"--configuration","Release","--output",output,"--nologo"},
            root,Path.Combine(root,"compile.out"),Path.Combine(root,"compile.err"),
            TimeSpan.FromMinutes(3));
        if(build.ExitCode!=0 || build.TimedOut || build.Cancelled)
            throw new ProfileException("DBM602","Fixture compiler failed. Logs: "+root,Failed);
        var dll=Path.Combine(output,"Fixture.dll");
        if(!File.Exists(dll)) throw new ProfileException("DBM603","Fixture output missing.",Failed);
        using var stream=File.OpenRead(dll);
        var sha=Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
        var run=await WindowsSupervisor.RunAsync(compiler,
            new[]{dll},output,Path.Combine(root,"run.out"),Path.Combine(root,"run.err"),
            TimeSpan.FromSeconds(20));
        if(run.ExitCode!=0 || run.TimedOut || run.Cancelled ||
           !(await File.ReadAllTextAsync(run.Stdout)).Contains("DBM_FIXTURE_ACCEPTED",StringComparison.Ordinal))
            throw new ProfileException("DBM604","Compiled fixture did not execute correctly. Logs: "+root,Failed);
        WriteJson(new {schema_version=1,command="engine-selftest",status="PASS",state="SUCCESS",
            fixture_sha256=sha,compile_duration_ms=build.DurationMs,execution_duration_ms=run.DurationMs,
            logs=root,acceptance=new{engine_fixture="PASS",studio_build="NOT RUN",nsis="NOT RUN",product="NOT RUN"}});
        return 0;
    }
}
