using System.Security.Cryptography;
using System.Text.Json;

namespace DrmBuildManager;

internal static partial class Program
{
    private static async Task<int> BuildAsync(Dictionary<string,string?> options)
    {
        EnsureOnly(options, "--root", "--workspace", "--project", "--ref", "--mode");
        if (Required(options,"--project") != "drmllmstudio")
            throw new ProfileException("DBM401", "Unknown project.", InvalidInput);
        var sha=Required(options,"--ref");
        var mode=Required(options,"--mode");
        if(mode!="installer") throw new ProfileException("DBM402","Portable layout is not source-verified.", Blocked);
        var root=ResolveRoot(options.GetValueOrDefault("--root"));
        var workspace=Path.GetFullPath(Required(options,"--workspace"));
        if(!Directory.Exists(Path.Combine(workspace,".git")))
            throw new ProfileException("DBM403","An existing dedicated clone is required.",Blocked);
        var profileFile=Path.Combine(root,"profiles","drmllmstudio","profile.json");
        var bytes=File.ReadAllBytes(profileFile);
        using var profile=JsonDocument.Parse(bytes);
        ValidateProfile(profile.RootElement);
        if(sha!=profile.RootElement.GetProperty("sourceSha").GetString())
            throw new ProfileException("DBM404","Source SHA does not match profile pin.",Blocked);
        if((File.GetAttributes(Path.Combine(workspace,".git")) & FileAttributes.ReparsePoint)!=0)
            throw new ProfileException("DBM424","Git directory is a reparse point.",Blocked);
        using var lease = new FileStream(Path.Combine(workspace,".git","drmbuildmanager.lock"),FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None);
        var origin=await Git(workspace,"remote","get-url","origin");
        if(origin!="https://github.com/dreamkinRU/drmLLMstudio.git")
            throw new ProfileException("DBM405","Unexpected Git origin.",Blocked);
        if(await Git(workspace,"rev-parse","HEAD")!=sha)
            throw new ProfileException("DBM406","Checkout does not match approved SHA. Run update first.",Blocked);
        if((await Git(workspace,"status","--porcelain","--untracked-files=all")).Length!=0)
            throw new ProfileException("DBM407","Workspace is not clean. Build rejected.",Blocked);
        if(!OperatingSystem.IsWindows())
            throw new ProfileException("DBM408","Build execution requires Windows Job Object.",Blocked);

        var runId=Guid.NewGuid().ToString("N");
        var logRoot=Path.Combine(root,".dbm-runs",runId);
        Directory.CreateDirectory(logRoot);
        var steps=new List<object>();
        var status="PASS";
        var index=0;
        var manifest=Path.Combine(logRoot,"run.json");
        using var cancellation=new CancellationTokenSource();
        ConsoleCancelEventHandler cancelHandler=(_,e)=>{e.Cancel=true;cancellation.Cancel();};
        Console.CancelKeyPress+=cancelHandler;
        if(Console.IsInputRedirected) _ = Task.Run(async ()=> { try { if(await Console.In.ReadLineAsync()=="stop") cancellation.Cancel(); } catch(ObjectDisposedException) {} });
        try {
            foreach(var step in profile.RootElement.GetProperty("steps").EnumerateArray()) {
                index++;
                var operation=step.GetProperty("operation").GetString();
                if(step.GetProperty("verification").GetString()!="VERIFIED")
                    throw new ProfileException("DBM409","Unverified step encountered.",Blocked);
                var cwd=ResolveInside(workspace,step.GetProperty("cwd").GetString()!);
                if(!Directory.Exists(cwd))
                    throw new ProfileException("DBM410","Step working directory is missing.",Blocked);
                var id=$"step-{index:D2}";
                if(cancellation.IsCancellationRequested) throw new ProfileException("DBM430","Build cancelled.",5);
                Console.Error.WriteLine($"[{id}] {operation}");
                var stdout=Path.Combine(logRoot,id+".out");
                var stderr=Path.Combine(logRoot,id+".err");
                WindowsSupervisor.RunResult? result=null;
                switch(operation) {
                    case "mkdir":
                        Directory.CreateDirectory(ResolveInside(cwd,step.GetProperty("to").GetString()!));
                        break;
                    case "copy":
                        var from=ResolveInside(workspace,step.GetProperty("from").GetString()!);
                        var to=ResolveInside(workspace,step.GetProperty("to").GetString()!);
                        if(!File.Exists(from)) throw new ProfileException("DBM411","Copy source missing.",Failed);
                        Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                        File.Copy(from,to,true);
                        break;
                    case "process":
                        var requested=step.GetProperty("executable").GetString()!;
                        var originalArgs=step.GetProperty("args").EnumerateArray().Select(x=>x.GetString()!).ToArray();
                        var (exe,args)=ResolveTrustedCommand(requested,originalArgs);
                        var env=new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
                        if(step.TryGetProperty("env",out var envEntry) && envEntry.ValueKind==JsonValueKind.Object) {
                            var allowed=new HashSet<string>(StringComparer.OrdinalIgnoreCase)
                                {"LLAMA_BUILD_SHARED_LIBS","GGML_CCACHE","GGML_NATIVE","CMAKE_BUILD_PARALLEL_LEVEL"};
                            foreach(var property in envEntry.EnumerateObject()) {
                                if(!allowed.Contains(property.Name) || property.Value.ValueKind!=JsonValueKind.String)
                                    throw new ProfileException("DBM412","Unapproved build environment variable.",Blocked);
                                env[property.Name]=property.Value.GetString()!;
                            }
                        }
                        result=await WindowsSupervisor.RunAsync(exe,args,cwd,stdout,stderr,TimeSpan.FromMinutes(45),cancellation.Token,env,liveLog:true);
                        if(result.Cancelled)
                            throw new ProfileException("DBM430",$"Step {id} cancelled.",5);
                        if(result.TimedOut || result.ExitCode!=0)
                            throw new ProfileException("DBM413",$"Step {id} failed; exit {result.ExitCode}, timeout {result.TimedOut}.",Failed);
                        break;
                    default:
                        throw new ProfileException("DBM414","Unsupported step.",Blocked);
                }
                steps.Add(new {id,operation,status="PASS",exit_code=result?.ExitCode,duration_ms=result?.DurationMs,stdout=result?.Stdout,stderr=result?.Stderr});
                await File.WriteAllTextAsync(manifest,JsonSerializer.Serialize(new{run_id=runId,source_sha=sha,profile_sha=Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant(),status="IN PROGRESS",steps},JsonOptions));
            }
        } catch(Exception ex) {
            status=ex is ProfileException e && e.ExitCode==5 ? "CANCELLED" : "FAIL";
            await File.WriteAllTextAsync(manifest,JsonSerializer.Serialize(new{run_id=runId,source_sha=sha,status,failed_step=index,error=ex.Message,steps},JsonOptions));
            throw new ProfileException("DBM415","Build "+status+" at step "+index+"; logs: "+logRoot+"; "+ex.Message,status=="CANCELLED" ? 5 : Failed);
        } finally {
            Console.CancelKeyPress-=cancelHandler;
        }
        var artifacts=new List<object>();
        try {
        foreach(var output in profile.RootElement.GetProperty("outputs").EnumerateArray()) {
            var path=output.GetProperty("path").GetString()!;
            var candidates=path.Contains('*') ? Directory.GetFiles(ResolveInside(workspace,Path.GetDirectoryName(path)!),Path.GetFileName(path)) : new[]{ResolveInside(workspace,path)};
            if(output.GetProperty("kind").GetString()=="nsis" && candidates.Length!=1)
                throw new ProfileException("DBM431","Expected exactly one NSIS installer.",Failed);
            foreach(var candidate in candidates.Where(File.Exists)) {
                if(new FileInfo(candidate).Length<=0)
                    throw new ProfileException("DBM432","Zero-length build output: "+candidate,Failed);
                using var stream=File.OpenRead(candidate);
                var hash=Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
                artifacts.Add(new{path=candidate,bytes=stream.Length,sha256=hash,kind=output.GetProperty("kind").GetString()});
            }
            if(candidates.Length==0 || candidates.All(x=>!File.Exists(x)))
                throw new ProfileException("DBM416","Required output missing: "+path,Failed);
        }
        } catch(Exception ex) {
            await File.WriteAllTextAsync(manifest,JsonSerializer.Serialize(new{run_id=runId,source_sha=sha,status="FAIL",stage="VERIFY",error=ex.Message,steps,artifacts},JsonOptions));
            throw new ProfileException("DBM433","Artifact verification failed; manifest: "+manifest+"; "+ex.Message,Failed);
        }
        await File.WriteAllTextAsync(manifest,JsonSerializer.Serialize(new{run_id=runId,source_sha=sha,profile_sha=Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant(),status,steps,artifacts},JsonOptions));
        WriteJson(new{schema_version=1,command="build",status,state="SUCCESS",run_id=runId,manifest,artifacts,acceptance=new{build="PASS",installer="NOT RUN",portable="NOT RUN",launch="NOT RUN",product="NOT RUN"}});
        return 0;
    }

    private static string ResolveInside(string root,string relative)
    {
        if(Path.IsPathFullyQualified(relative)) throw new ProfileException("DBM420","Absolute profile path rejected.",Blocked);
        var full=Path.GetFullPath(Path.Combine(root,relative));
        var prefix=Path.TrimEndingDirectorySeparator(Path.GetFullPath(root))+Path.DirectorySeparatorChar;
        if(!full.StartsWith(prefix,StringComparison.OrdinalIgnoreCase) && full!=Path.TrimEndingDirectorySeparator(root))
            throw new ProfileException("DBM421","Profile path escapes workspace.",Blocked);
        var cursor=full;
        var normalizedRoot=Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
        while(cursor.StartsWith(prefix,StringComparison.OrdinalIgnoreCase) ||
              string.Equals(cursor,normalizedRoot,StringComparison.OrdinalIgnoreCase)) {
            if((File.Exists(cursor) || Directory.Exists(cursor)) &&
               (File.GetAttributes(cursor) & FileAttributes.ReparsePoint)!=0)
                throw new ProfileException("DBM434","Reparse segment in profile path.",Blocked);
            if(string.Equals(cursor,normalizedRoot,StringComparison.OrdinalIgnoreCase)) break;
            cursor=Path.GetDirectoryName(cursor) ?? "";
        }
        return full;
    }

    private static (string Executable,string[] Args) ResolveTrustedCommand(string name,string[] args)
    {
        if(name=="npm") {
            var node=ResolveTrustedExecutable("node");
            var npmScript=Path.GetFullPath(Path.Combine(Path.GetDirectoryName(node)!,"node_modules","npm","bin","npm-cli.js"));
            if(!File.Exists(npmScript) || (File.GetAttributes(npmScript) & FileAttributes.ReparsePoint)!=0)
                throw new ProfileException("DBM425","npm-cli.js not found beside approved node.exe.",Blocked);
            return (node,new[]{npmScript}.Concat(args).ToArray());
        }
        return (ResolveTrustedExecutable(name),args);
    }

    private static string ResolveTrustedExecutable(string name)
    {
        if(!new[]{"git","cargo","node","python","dotnet"}.Contains(name,StringComparer.Ordinal))
            throw new ProfileException("DBM422","Executable is not on reviewed allowlist.",Blocked);
        var path=Environment.GetEnvironmentVariable("PATH") ?? "";
        foreach(var dir in path.Split(Path.PathSeparator,StringSplitOptions.RemoveEmptyEntries)) {
            var candidate=Path.Combine(dir,name+".exe");
            if(File.Exists(candidate) && (File.GetAttributes(candidate) & FileAttributes.ReparsePoint)==0)
                return Path.GetFullPath(candidate);
        }
        throw new ProfileException("DBM423","Trusted executable not found: "+name,Blocked);
    }
}
