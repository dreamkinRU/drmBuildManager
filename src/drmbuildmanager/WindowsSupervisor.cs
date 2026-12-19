using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace DrmBuildManager;

/// <summary>Windows Job Object process supervisor. The child is created suspended and
/// assigned to a kill-on-close Job before any of its code runs.</summary>
internal static class WindowsSupervisor
{
    private const uint CreateSuspended = 0x00000004;
    private const uint CreateNoWindow = 0x08000000;
    private const uint CreateUnicodeEnvironment = 0x00000400;
    private const uint JobKillOnClose = 0x00002000;
    private const int JobExtendedLimitInformation = 9;
    private const uint WaitObject0 = 0, WaitTimeout = 258;
    private const uint Infinite = 0xffffffff;
    private const uint HandleFlagInherit = 1;

    [StructLayout(LayoutKind.Sequential)] private struct SecurityAttributes
    { public uint Length; public nint SecurityDescriptor; [MarshalAs(UnmanagedType.Bool)] public bool InheritHandle; }
    [StructLayout(LayoutKind.Sequential)] private struct StartupInfo
    {
        public uint Size; public nint Reserved; public nint Desktop; public nint Title;
        public uint X; public uint Y; public uint XSize; public uint YSize;
        public uint XCountChars; public uint YCountChars; public uint FillAttribute;
        public uint Flags; public ushort ShowWindow; public ushort Reserved2;
        public nint Reserved3; public nint StdInput; public nint StdOutput; public nint StdError;
    }
    [StructLayout(LayoutKind.Sequential)] private struct ProcessInformation
    { public nint Process; public nint Thread; public uint ProcessId; public uint ThreadId; }
    [StructLayout(LayoutKind.Sequential)] private struct JobBasicLimit
    {
        public long PerProcessUserTimeLimit; public long PerJobUserTimeLimit;
        public uint LimitFlags; public nuint MinimumWorkingSetSize, MaximumWorkingSetSize;
        public uint ActiveProcessLimit; public nuint Affinity;
        public uint PriorityClass; public uint SchedulingClass;
    }
    [StructLayout(LayoutKind.Sequential)] private struct IoCounters
    {
        public ulong ReadOperationCount, WriteOperationCount, OtherOperationCount;
        public ulong ReadTransferCount, WriteTransferCount, OtherTransferCount;
    }
    [StructLayout(LayoutKind.Sequential)] private struct JobExtendedLimit
    {
        public JobBasicLimit BasicLimitInformation; public IoCounters IoInfo;
        public nuint ProcessMemoryLimit; public nuint JobMemoryLimit;
        public nuint PeakProcessMemoryUsed; public nuint PeakJobMemoryUsed;
    }

    [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CreateProcessW(string? app, System.Text.StringBuilder command, nint pa, nint ta, bool inherit, uint flags, nint environment, string cwd, ref StartupInfo startup, out ProcessInformation info);
    [DllImport("kernel32.dll", SetLastError=true)] private static extern nint CreateJobObjectW(nint attributes, string? name);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetInformationJobObject(nint job, int infoClass, ref JobExtendedLimit info, uint length);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AssignProcessToJobObject(nint job, nint process);
    [DllImport("kernel32.dll", SetLastError=true)] private static extern uint ResumeThread(nint thread);
    [DllImport("kernel32.dll", SetLastError=true)] private static extern uint WaitForSingleObject(nint handle, uint timeout);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetExitCodeProcess(nint process, out uint exitCode);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool TerminateJobObject(nint job, uint exitCode);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool TerminateProcess(nint process, uint exitCode);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CloseHandle(nint handle);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CreatePipe(out nint read, out nint write, ref SecurityAttributes attributes, uint size);
    [DllImport("kernel32.dll", SetLastError=true)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetHandleInformation(nint handle, uint mask, uint flags);
    [DllImport("kernel32.dll", SetLastError=true)] private static extern uint GetLastError();

    private const uint StartupUseStdHandles = 0x00000100;
    [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
    private static extern nint CreateFileW(string filename, uint access, uint share, ref SecurityAttributes attrs,
        uint creation, uint flags, nint template);
    private sealed class OwnedHandle(nint handle) : IDisposable
    {
        public nint Value { get; private set; } = handle;
        public nint Release() { var x = Value; Value = 0; return x; }
        public void Dispose() { if (Value != 0 && Value != -1) CloseHandle(Value); Value = 0; }
    }

    private static string QuoteArg(string value)
    {
        if (value.Length > 0 && !value.Any(c => c == '"' || char.IsWhiteSpace(c))) return value;
        var builder = new System.Text.StringBuilder("\"");
        var slashes = 0;
        foreach (var ch in value)
        {
            if (ch == '\\') { slashes++; continue; }
            if (ch == '"') { builder.Append('\\', slashes * 2 + 1); builder.Append('"'); slashes = 0; continue; }
            builder.Append('\\', slashes); slashes = 0; builder.Append(ch);
        }
        builder.Append('\\', slashes * 2);
        builder.Append('"');
        return builder.ToString();
    }

    internal static async Task<RunResult> RunAsync(string executable, IReadOnlyList<string> args, string cwd,
        string stdoutPath, string stderrPath, TimeSpan timeout, CancellationToken cancellation = default, IReadOnlyDictionary<string,string>? overrides = null, bool liveLog = false)
    {
        if (!OperatingSystem.IsWindows()) throw new PlatformNotSupportedException("Windows Job Object required.");
        if (!Path.IsPathFullyQualified(executable) || !File.Exists(executable))
            throw new FileNotFoundException("Executable must be an existing absolute file.", executable);
        if (!Directory.Exists(cwd) || timeout <= TimeSpan.Zero) throw new ArgumentException("Invalid working directory or timeout.");

        var security = new SecurityAttributes { Length=(uint)Marshal.SizeOf<SecurityAttributes>(), InheritHandle=true };
        if (!CreatePipe(out var stdoutRead, out var stdoutWrite, ref security, 0))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        using var outRead = new OwnedHandle(stdoutRead);
        using var outWrite = new OwnedHandle(stdoutWrite);
        if (!CreatePipe(out var stderrRead, out var stderrWrite, ref security, 0))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        using var errRead = new OwnedHandle(stderrRead);
        using var errWrite = new OwnedHandle(stderrWrite);
        if (!SetHandleInformation(outRead.Value, HandleFlagInherit, 0) ||
            !SetHandleInformation(errRead.Value, HandleFlagInherit, 0))
            throw new Win32Exception(Marshal.GetLastWin32Error());

        using var job = new OwnedHandle(CreateJobObjectW(0, null));
        if (job.Value == 0) throw new Win32Exception(Marshal.GetLastWin32Error());
        var limits = new JobExtendedLimit();
        limits.BasicLimitInformation.LimitFlags = JobKillOnClose;
        if (!SetInformationJobObject(job.Value, JobExtendedLimitInformation,
            ref limits, (uint)Marshal.SizeOf<JobExtendedLimit>()))
            throw new Win32Exception(Marshal.GetLastWin32Error());

        using var stdin = new OwnedHandle(CreateFileW("NUL", 0x80000000, 0x00000003, ref security, 3, 0x80, 0));
        if(stdin.Value == -1 || stdin.Value == 0) throw new Win32Exception(Marshal.GetLastWin32Error());
        var command = new System.Text.StringBuilder(QuoteArg(executable));
        foreach (var a in args) command.Append(' ').Append(QuoteArg(a));
        var startup = new StartupInfo {
            Size = (uint)Marshal.SizeOf<StartupInfo>(),
            Flags = StartupUseStdHandles, StdInput = stdin.Value,
            StdOutput = outWrite.Value, StdError = errWrite.Value
        };
        var clock = Stopwatch.StartNew();
        nint environment = 0;
        ProcessInformation pi;
        try {
            if (overrides is not null && overrides.Count > 0) {
                var entries = new SortedDictionary<string,string>(StringComparer.OrdinalIgnoreCase);
                foreach (System.Collections.DictionaryEntry e in Environment.GetEnvironmentVariables())
                    if (e.Key is string key && !key.StartsWith('=') && e.Value is string value)
                        entries[key] = value;
                foreach (var e in overrides) {
                    if (e.Key.Contains('=') || e.Key.IndexOf(char.MinValue) >= 0 || e.Value.IndexOf(char.MinValue) >= 0)
                        throw new ArgumentException("Invalid environment entry.");
                    entries[e.Key] = e.Value;
                }
                var block = string.Join(char.MinValue.ToString(), entries.Select(e => e.Key + "=" + e.Value)) + new string(char.MinValue, 2);
                environment = Marshal.StringToHGlobalUni(block);
            }
            if (!CreateProcessW(executable, command, 0, 0, true,
                CreateSuspended | CreateNoWindow | (environment == 0 ? 0u : CreateUnicodeEnvironment),
                environment, cwd, ref startup, out pi))
                throw new Win32Exception(Marshal.GetLastWin32Error());
        } finally {
            if (environment != 0) Marshal.FreeHGlobal(environment);
        }
        using var child = new OwnedHandle(pi.Process);
        using var thread = new OwnedHandle(pi.Thread);
        if (!AssignProcessToJobObject(job.Value, child.Value)) {
            var error=Marshal.GetLastWin32Error();
            if (!TerminateProcess(child.Value, 1) || WaitForSingleObject(child.Value, 10000)!=WaitObject0)
                throw new IOException("Job assignment failed and suspended process termination is unconfirmed.");
            throw new Win32Exception(error);
        }
        if (ResumeThread(thread.Value) == uint.MaxValue) {
            var error=Marshal.GetLastWin32Error();
            if (!TerminateJobObject(job.Value, 1) || WaitForSingleObject(child.Value, 10000)!=WaitObject0)
                throw new IOException("Resume failed and process termination is unconfirmed.");
            throw new Win32Exception(error);
        }
        thread.Dispose();
        stdin.Dispose();
        outWrite.Dispose();
        errWrite.Dispose();

        Directory.CreateDirectory(Path.GetDirectoryName(stdoutPath)!);
        Directory.CreateDirectory(Path.GetDirectoryName(stderrPath)!);
        using var stdoutStream = new FileStream(new SafeFileHandle(outRead.Release(), true), FileAccess.Read);
        using var stderrStream = new FileStream(new SafeFileHandle(errRead.Release(), true), FileAccess.Read);
        using var stdoutFile = File.Create(stdoutPath);
        using var stderrFile = File.Create(stderrPath);
        var outTask = Pump(stdoutStream, stdoutFile, liveLog);
        var errTask = Pump(stderrStream, stderrFile, liveLog);
        bool timedOut = false, cancelled = false;
        using var linked = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        linked.CancelAfter(timeout);
        try {
            uint state;
            while ((state = WaitForSingleObject(child.Value, 100)) == WaitTimeout)
                await Task.Delay(20, linked.Token);
            if (state != WaitObject0) throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        catch (OperationCanceledException) {
            cancelled = cancellation.IsCancellationRequested;
            timedOut = !cancelled;
            if (!TerminateJobObject(job.Value, 1)) throw new Win32Exception(Marshal.GetLastWin32Error());
            if (WaitForSingleObject(child.Value, 10000) != WaitObject0)
                throw new IOException("Child termination not confirmed.");
        }
        if (!GetExitCodeProcess(child.Value, out var rawExit))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        // A compiler may have spawned background grandchildren that inherited pipes.
        // Once the supervised parent exits, terminate the job before draining streams.
        if (!timedOut && !cancelled && !TerminateJobObject(job.Value, rawExit))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        await Task.WhenAll(outTask, errTask).WaitAsync(TimeSpan.FromSeconds(15));
        clock.Stop();
        return new RunResult(unchecked((int)rawExit), clock.ElapsedMilliseconds, timedOut, cancelled, stdoutPath, stderrPath);
    }

    private static async Task Pump(Stream input, Stream output, bool live)
    {
        if (!live) { await input.CopyToAsync(output); return; }
        var buffer = new byte[4096];
        var decoder = System.Text.Encoding.UTF8.GetDecoder();
        var chars = new char[4096];
        int count;
        while ((count = await input.ReadAsync(buffer)) > 0) {
            await output.WriteAsync(buffer.AsMemory(0,count));
            var length=decoder.GetChars(buffer,0,count,chars,0,false);
            Console.Error.Write(chars,0,length);
        }
        var tail=decoder.GetChars(Array.Empty<byte>(),0,0,chars,0,true);
        Console.Error.Write(chars,0,tail);
    }
    internal sealed record RunResult(int ExitCode, long DurationMs, bool TimedOut, bool Cancelled, string Stdout, string Stderr);
}
