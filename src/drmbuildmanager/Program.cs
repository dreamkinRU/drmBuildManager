using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace DrmBuildManager;

internal static partial class Program
{
    private const int InvalidInput = 2;
    private const int Blocked = 3;
    private const int Failed = 4;
    private const int InternalError = 6;
    private static readonly JsonSerializerOptions JsonOptions = new() { WriteIndented = true };

    public static async Task<int> Main(string[] args)
    {
        try
        {
            // Installer smoke checks project/profile discovery, not model generation.
            if (args.Length == 1 && args[0] == "--smoke-test")
                return Projects(new Dictionary<string, string?>(StringComparer.Ordinal));
            if (args.Length == 0 || !args.Contains("--json", StringComparer.Ordinal))
                return EmitError("DBM001", "A command and --json are required.", InvalidInput);

            var command = args[0];
            var parsed = Parse(args.Skip(1).Where(x => x != "--json").ToArray());
            if (parsed.Error is not null) return EmitError("DBM002", parsed.Error, InvalidInput);

            return command switch
            {
                "doctor" => await DoctorAsync(),
                "projects" => Projects(parsed.Values),
                "plan" => Plan(parsed.Values),
                "update" => await UpdateSource(parsed.Values),
                "build" => await BuildAsync(parsed.Values),
                "fixture" => await FixtureAsync(parsed.Values),
                "supervisor-selftest" => await SupervisorSelftestAsync(parsed.Values),
                "engine-selftest" => await EngineSelftestAsync(parsed.Values),
                _ => EmitError("DBM003", $"Unknown command '{command}'.", InvalidInput)
            };
        }
        catch (ProfileException ex) { return EmitError(ex.Code, ex.Message, ex.ExitCode); }
        catch (Exception ex)
        {
            return EmitError("DBM999", $"{ex.GetType().Name}: {ex.Message}", InternalError);
        }
    }

    private static (Dictionary<string, string?> Values, string? Error) Parse(string[] args)
    {
        var values = new Dictionary<string, string?>(StringComparer.Ordinal);
        for (var i = 0; i < args.Length; i++)
        {
            var key = args[i];
            if (!key.StartsWith("--", StringComparison.Ordinal))
                return (values, $"Unexpected argument '{key}'.");
            if (!values.TryAdd(key, null)) return (values, $"Duplicate option '{key}'.");
            if (i + 1 < args.Length && !args[i + 1].StartsWith("--", StringComparison.Ordinal))
                values[key] = args[++i];
        }
        return (values, null);
    }

    private static int DoctorAsyncPlaceholder() => 0;

    private static async Task<int> DoctorAsync()
    {
        var tools = new[]
        {
            ("git", new[] { "--version" }),
            ("dotnet", new[] { "--list-sdks" }),
            ("cargo", new[] { "--version" }),
            ("node", new[] { "--version" }),
            ("python", new[] { "--version" }),
            ("makensis", new[] { "/VERSION" })
        };
        var results = new List<object>();
        foreach (var (name, arguments) in tools)
            results.Add(await ProbeAsync(name, arguments, TimeSpan.FromSeconds(4)));

        var result = new
        {
            schema_version = 1,
            command = "doctor",
            status = "PASS",
            state = "SUCCESS",
            started_at = DateTimeOffset.UtcNow,
            host = new
            {
                os = RuntimeInformation.OSDescription,
                os_version = Environment.OSVersion.Version.ToString(),
                architecture = RuntimeInformation.OSArchitecture.ToString(),
                process_architecture = RuntimeInformation.ProcessArchitecture.ToString()
            },
            tools = results,
            acceptance = new { build = "NOT RUN", portable = "NOT RUN", installer = "NOT RUN", launch = "NOT RUN", smoke = "NOT RUN", product = "NOT RUN" },
            warnings = new[] { "Doctor probes are observations only; no tool installation or product acceptance is performed." }
        };
        WriteJson(result);
        return 0;
    }

    private static async Task<object> ProbeAsync(string executable, string[] arguments, TimeSpan timeout)
    {
        var start = DateTimeOffset.UtcNow;
        try
        {
            using var process = new Process();
            process.StartInfo = new ProcessStartInfo
            {
                FileName = executable,
                UseShellExecute = false,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                CreateNoWindow = true
            };
            foreach (var arg in arguments) process.StartInfo.ArgumentList.Add(arg);
            if (!process.Start()) throw new InvalidOperationException("Process did not start.");
            var stdoutTask = ReadBoundedAsync(process.StandardOutput, 8192);
            var stderrTask = ReadBoundedAsync(process.StandardError, 8192);
            using var cts = new CancellationTokenSource(timeout);
            try { await process.WaitForExitAsync(cts.Token); }
            catch (OperationCanceledException)
            {
                try { process.Kill(entireProcessTree: true); } catch { }
                await process.WaitForExitAsync();
                return new { id = executable, path = executable, version = (string?)null, status = "BLOCKED", exit_code = (int?)null, duration_ms = (long)(DateTimeOffset.UtcNow - start).TotalMilliseconds, error = "Probe timed out." };
            }
            var stdout = await stdoutTask;
            var stderr = await stderrTask;
            var text = string.IsNullOrWhiteSpace(stdout) ? stderr : stdout;
            return new
            {
                id = executable, path = executable,
                version = text.Length > 0 ? text.Trim().Replace("\r", "").Split('\n')[0] : null,
                status = process.ExitCode == 0 ? "PASS" : "FAIL",
                exit_code = process.ExitCode,
                duration_ms = (long)(DateTimeOffset.UtcNow - start).TotalMilliseconds,
                error = process.ExitCode == 0 ? null : "Probe returned a non-zero exit code."
            };
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            return new { id = executable, path = (string?)null, version = (string?)null, status = "BLOCKED", exit_code = (int?)null, duration_ms = (long)(DateTimeOffset.UtcNow - start).TotalMilliseconds, error = "Tool unavailable or could not be started." };
        }
    }

    private static async Task<string> ReadBoundedAsync(StreamReader reader, int maxChars)
    {
        var buffer = new char[1024];
        var output = new StringBuilder();
        while (true)
        {
            var count = await reader.ReadAsync(buffer);
            if (count == 0) break;
            if (output.Length < maxChars)
                output.Append(buffer, 0, Math.Min(count, maxChars - output.Length));
        }
        return output.ToString();
    }

    private static int Projects(Dictionary<string, string?> options)
    {
        EnsureOnly(options, "--root");
        var root = ResolveRoot(options.GetValueOrDefault("--root"));
        var profilesRoot = Path.Combine(root, "profiles");
        if (!Directory.Exists(profilesRoot))
            throw new ProfileException("DBM101", "Profiles directory was not found.", Blocked);

        var profiles = new List<object>();
        foreach (var path in Directory.EnumerateFiles(profilesRoot, "profile.json", SearchOption.AllDirectories).Order(StringComparer.Ordinal))
        {
            var bytes = File.ReadAllBytes(path);
            using var document = JsonDocument.Parse(bytes);
            ValidateProfile(document.RootElement);
            var profile = document.RootElement;
            profiles.Add(new
            {
                id = Path.GetFileName(Path.GetDirectoryName(path)),
                path = Path.GetRelativePath(root, path).Replace('\\', '/'),
                sha256 = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant(),
                source_sha = profile.GetProperty("sourceSha").GetString(),
                target = profile.GetProperty("target").GetString(),
                step_count = profile.GetProperty("steps").GetArrayLength(),
                outputs = profile.GetProperty("outputs").EnumerateArray().Select(x => new { kind = x.GetProperty("kind").GetString(), path = x.GetProperty("path").GetString(), verification = x.GetProperty("verification").GetString(), execution = x.GetProperty("execution").GetString() }).ToArray()
            });
        }

        WriteJson(new { schema_version = 1, command = "projects", status = "PASS", state = "SUCCESS", profiles });
        return 0;
    }

    private static int Plan(Dictionary<string, string?> options)
    {
        EnsureOnly(options, "--root", "--project", "--ref", "--mode");
        var project = Required(options, "--project");
        if (project != "drmllmstudio") throw new ProfileException("DBM206", "Unregistered project.", InvalidInput);
        var requestedRef = Required(options, "--ref");
        var mode = Required(options, "--mode");
        if (mode is not ("portable" or "installer"))
            throw new ProfileException("DBM201", "Mode must be portable or installer.", InvalidInput);
        if (requestedRef.Length != 40 || requestedRef.Any(c => !Uri.IsHexDigit(c)))
            throw new ProfileException("DBM202", "Ref must be a full 40-character commit SHA.", InvalidInput);

        var root = ResolveRoot(options.GetValueOrDefault("--root"));
        var profilePath = Path.Combine(root, "profiles", project, "profile.json");
        if (!File.Exists(profilePath))
            throw new ProfileException("DBM203", $"Profile '{project}' was not found.", Blocked);
        var bytes = File.ReadAllBytes(profilePath);
        using var document = JsonDocument.Parse(bytes);
        ValidateProfile(document.RootElement);
        var profile = document.RootElement;
        var sourceSha = profile.GetProperty("sourceSha").GetString()!;
        if (!string.Equals(sourceSha, requestedRef, StringComparison.OrdinalIgnoreCase))
            throw new ProfileException("DBM204", "Requested ref does not equal the source-pinned profile SHA.", Blocked);

        var outputs = profile.GetProperty("outputs").EnumerateArray().ToArray();
        if (mode == "portable" && !outputs.Any(x => x.GetProperty("kind").GetString() == "portable"))
            throw new ProfileException("DBM205", "Portable output is not defined by this profile; plan is blocked.", Blocked);

        var steps = profile.GetProperty("steps").EnumerateArray().Select((step, index) => new
        {
            id = $"step-{index + 1:D2}",
            operation = step.GetProperty("operation").GetString(),
            cwd = step.GetProperty("cwd").GetString(),
            executable = step.TryGetProperty("executable", out var executable) ? executable.GetString() : null,
            args = step.TryGetProperty("args", out var args) ? args.EnumerateArray().Select(a => a.GetString()).ToArray() : Array.Empty<string?>(),
            from = step.TryGetProperty("from", out var from) ? from.GetString() : null,
            to = step.TryGetProperty("to", out var to) ? to.GetString() : null,
            env = step.TryGetProperty("env", out var env) ? env.EnumerateObject().ToDictionary(p => p.Name, p => p.Value.GetString()) : new Dictionary<string, string?>(),
            verification = step.GetProperty("verification").GetString(),
            source = step.GetProperty("source").GetString(),
            execution = step.GetProperty("execution").GetString()
        }).ToArray();

        var result = new
        {
            schema_version = 1, command = "plan", run_id = (string?)null, status = "PASS", state = "SUCCESS",
            source = new { repository = "dreamkinRU/drmLLMstudio", @ref = requestedRef, sha = sourceSha, dirty = (bool?)null },
            profile = new { id = project, sha256 = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant() },
            mode, steps,
            outputs = outputs.Select(x => new { kind = x.GetProperty("kind").GetString(), path = x.GetProperty("path").GetString(), verification = x.GetProperty("verification").GetString(), execution = x.GetProperty("execution").GetString() }).ToArray(),
            acceptance = new { build = "NOT RUN", portable = "NOT RUN", installer = "NOT RUN", launch = "NOT RUN", smoke = "NOT RUN", product = "NOT RUN" },
            warnings = new[] { "Plan generation does not fetch, checkout, build, package, install, or launch the project." }
        };
        WriteJson(result);
        return 0;
    }

    private static void ValidateProfile(JsonElement root)
    {
        RequireObject(root, "profile");
        EnsureProperties(root, "sourceSha", "target", "steps", "outputs");
        var sha = RequiredString(root, "sourceSha");
        if (sha.Length != 40 || sha.Any(c => !Uri.IsHexDigit(c))) throw new ProfileException("DBM110", "Invalid sourceSha.", Blocked);
        if (root.GetProperty("target").GetString() != "x86_64-pc-windows-msvc") throw new ProfileException("DBM111", "Unsupported target.", Blocked);
        var steps = root.GetProperty("steps");
        if (steps.ValueKind != JsonValueKind.Array || steps.GetArrayLength() == 0) throw new ProfileException("DBM112", "steps must be a non-empty array.", Blocked);
        foreach (var step in steps.EnumerateArray())
        {
            RequireObject(step, "step");
            EnsureProperties(step, "cwd", "operation", "executable", "args", "from", "to", "env", "verification", "source", "execution");
            _ = RequiredString(step, "cwd");
            var operation = RequiredString(step, "operation");
            if (operation is not ("process" or "mkdir" or "copy")) throw new ProfileException("DBM113", "Unknown operation.", Blocked);
            if (operation == "process")
            {
                _ = RequiredString(step, "executable");
                var args = step.GetProperty("args");
                if (args.ValueKind != JsonValueKind.Array || args.EnumerateArray().Any(a => a.ValueKind != JsonValueKind.String))
                    throw new ProfileException("DBM114", "Process args must be an array of strings.", Blocked);
            }
            if (operation == "copy") { _ = RequiredString(step, "from"); _ = RequiredString(step, "to"); }
            if (operation == "mkdir") _ = RequiredString(step, "to");
            var verification = RequiredString(step, "verification");
            if (verification is not ("VERIFIED" or "NOT VERIFIED")) throw new ProfileException("DBM115", "Invalid verification state.", Blocked);
            if (RequiredString(step, "execution") != "NOT RUN") throw new ProfileException("DBM116", "Profile execution state must remain NOT RUN.", Blocked);
            _ = RequiredString(step, "source");
            if (step.TryGetProperty("env", out var env) && env.ValueKind != JsonValueKind.Object)
                throw new ProfileException("DBM117", "env must be an object.", Blocked);
        }
        var outputs = root.GetProperty("outputs");
        if (outputs.ValueKind != JsonValueKind.Array || outputs.GetArrayLength() == 0) throw new ProfileException("DBM118", "outputs must be a non-empty array.", Blocked);
        foreach (var output in outputs.EnumerateArray())
        {
            RequireObject(output, "output");
            EnsureProperties(output, "kind", "path", "verification", "execution");
            if (!new[] { "desktop", "worker", "nsis", "portable", "vulkan-probe" }.Contains(RequiredString(output, "kind"), StringComparer.Ordinal))
                throw new ProfileException("DBM119", "Unknown output kind.", Blocked);
            _ = RequiredString(output, "path");
            if (RequiredString(output, "verification") is not ("VERIFIED" or "NOT VERIFIED")) throw new ProfileException("DBM120", "Invalid output verification state.", Blocked);
            if (RequiredString(output, "execution") != "NOT RUN") throw new ProfileException("DBM121", "Output execution state must remain NOT RUN.", Blocked);
        }
    }

    private static void RequireObject(JsonElement value, string name)
    {
        if (value.ValueKind != JsonValueKind.Object) throw new ProfileException("DBM122", $"{name} must be an object.", Blocked);
    }

    private static void EnsureProperties(JsonElement value, params string[] allowed)
    {
        var set = new HashSet<string>(allowed, StringComparer.Ordinal);
        foreach (var property in value.EnumerateObject())
            if (!set.Contains(property.Name)) throw new ProfileException("DBM123", $"Unknown property '{property.Name}'.", Blocked);
        foreach (var required in allowed.Where(x => x is "sourceSha" or "target" or "steps" or "outputs" or "cwd" or "operation" or "verification" or "source" or "execution" or "kind" or "path"))
            if (!value.TryGetProperty(required, out _)) throw new ProfileException("DBM124", $"Missing property '{required}'.", Blocked);
    }

    private static string RequiredString(JsonElement value, string property)
    {
        if (!value.TryGetProperty(property, out var item) || item.ValueKind != JsonValueKind.String || string.IsNullOrWhiteSpace(item.GetString()))
            throw new ProfileException("DBM125", $"Missing or invalid string '{property}'.", Blocked);
        return item.GetString()!;
    }

    private static string Required(Dictionary<string, string?> values, string key) =>
        values.TryGetValue(key, out var value) && !string.IsNullOrWhiteSpace(value)
            ? value
            : throw new ProfileException("DBM126", $"Required option {key} is missing.", InvalidInput);

    private static void EnsureOnly(Dictionary<string, string?> values, params string[] allowed)
    {
        var set = new HashSet<string>(allowed, StringComparer.Ordinal);
        var unknown = values.Keys.FirstOrDefault(x => !set.Contains(x));
        if (unknown is not null) throw new ProfileException("DBM127", $"Unknown option '{unknown}'.", InvalidInput);
    }

    private static string ResolveRoot(string? requested)
    {
        var start = requested is null ? Directory.GetCurrentDirectory() : Path.GetFullPath(requested);
        if (!Directory.Exists(start)) throw new ProfileException("DBM128", "Root directory does not exist.", Blocked);
        DirectoryInfo? current = new DirectoryInfo(start);
        while (current is not null)
        {
            if (Directory.Exists(Path.Combine(current.FullName, "profiles"))) return current.FullName;
            current = current.Parent;
        }
        throw new ProfileException("DBM129", "Could not locate repository root containing profiles/.", Blocked);
    }

    private static void WriteJson<T>(T value) => Console.Out.WriteLine(JsonSerializer.Serialize(value, JsonOptions));

    private static int EmitError(string code, string message, int exitCode)
    {
        WriteJson(new { schema_version = 1, command = Environment.GetCommandLineArgs().ElementAtOrDefault(1), status = exitCode == Blocked ? "BLOCKED" : "FAIL", state = exitCode == Blocked ? "BLOCKED" : exitCode == 5 ? "CANCELLED" : "FAILED", errors = new[] { new { code, message, stage = "VALIDATE", remediation = "Correct the input or satisfy the stated prerequisite." } } });
        return exitCode;
    }

    private sealed class ProfileException(string code, string message, int exitCode) : Exception(message)
    {
        public string Code { get; } = code;
        public int ExitCode { get; } = exitCode;
    }
}
