using System.Diagnostics;
using System.Text.Json;
using System.Drawing;
using System.Windows.Forms;

namespace DrmBuildManager.Gui;
internal static class Program
{
    [STAThread] static void Main() { ApplicationConfiguration.Initialize(); Application.Run(new ConsoleForm()); }
}
internal sealed class ConsoleForm : Form
{
    readonly Color surface=Color.FromArgb(18,24,32), ink=Color.FromArgb(234,241,245), green=Color.FromArgb(115,218,180);
    readonly ComboBox projects=new(){DropDownStyle=ComboBoxStyle.DropDownList,Width=300};
    readonly ComboBox mode=new(){DropDownStyle=ComboBoxStyle.DropDownList,Width=160};
    readonly TextBox workspace=new(){Width=350}, sha=new(){Width=350,ReadOnly=true};
    readonly TextBox log=new(){Multiline=true,ReadOnly=true,ScrollBars=ScrollBars.Both,Dock=DockStyle.Fill,WordWrap=false};
    readonly Label state=new(){AutoSize=true,Text="Не проверен"}, elapsed=new(){AutoSize=true,Text="—"}, artifacts=new(){AutoSize=true,Text="—"};
    readonly List<Button> actions=new();
    readonly string root=AppContext.BaseDirectory;
    bool busy;
    Process? active;
    readonly Button stop=new(){Text="Остановить сборку",Width=210,Height=38,Enabled=false};
    sealed record Project(string Id,string Sha) { public override string ToString()=>Id; }
    public ConsoleForm()
    {
        Text="drmBuildManager — Operations Console"; Width=1250; Height=800; MinimumSize=new Size(850,600);
        BackColor=Color.FromArgb(11,14,18); ForeColor=ink; Font=new Font("Segoe UI",10);
        var shell=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=2,RowCount=1};
        shell.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,244)); shell.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100)); Controls.Add(shell);
        var nav=Stack(); nav.BackColor=Color.FromArgb(14,20,27); shell.Controls.Add(nav,0,0);
        nav.Controls.Add(Heading("drmBuildManager")); nav.Controls.Add(Heading("BUILD OPERATIONS"));
        Add(nav,"Панель сборки",()=>Task.CompletedTask); Add(nav,"Проекты — обновить",LoadProjects);
        Add(nav,"История запусков",History); Add(nav,"Диагностика",()=>Execute("doctor"));
        Add(nav,"Настройки — папка проекта",()=>{Choose();return Task.CompletedTask;});
        var main=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(24),RowCount=3,ColumnCount=1};
        main.RowStyles.Add(new RowStyle(SizeType.Absolute,80)); main.RowStyles.Add(new RowStyle(SizeType.Absolute,85)); main.RowStyles.Add(new RowStyle(SizeType.Percent,100)); shell.Controls.Add(main,1,0);
        main.Controls.Add(Heading("Панель управления сборками"),0,0);
        var stats=new FlowLayoutPanel{Dock=DockStyle.Fill}; main.Controls.Add(stats,0,1);
        foreach(var pair in new[]{("Статус движка",state),("Время операции",elapsed),("Артефакты",artifacts)}) {var p=Stack();p.Dock=DockStyle.None;p.Width=200;p.Height=75;p.Controls.Add(Heading(pair.Item1));p.Controls.Add(pair.Item2);stats.Controls.Add(p);}
        var body=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=2};body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,55));body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,45));main.Controls.Add(body,0,2);
        var config=Stack();body.Controls.Add(config,0,0);config.Controls.Add(Heading("Конфигурация сборки"));
        config.Controls.Add(Heading("Выбранный проект"));config.Controls.Add(projects);projects.SelectedIndexChanged+=(_,_)=>sha.Text=(projects.SelectedItem as Project)?.Sha??"";
        config.Controls.Add(Heading("Рабочая папка (существующий Git clone)"));config.Controls.Add(workspace);Add(config,"Выбрать папку",()=>{Choose();return Task.CompletedTask;});
        config.Controls.Add(Heading("Режим выпуска"));mode.Items.AddRange(new object[]{"installer","portable"});mode.SelectedIndex=0;config.Controls.Add(mode);
        config.Controls.Add(Heading("Коммит исходников"));config.Controls.Add(sha);
        Add(config,"01  Обновить исходники",()=>Execute("update"));Add(config,"02  Проверить инструменты",()=>Execute("doctor"));
        Add(config,"03  Запустить сборку",()=>Execute("build"),true);Add(config,"Предпросмотр плана",()=>Execute("plan")); config.Controls.Add(stop); stop.Click+=async (_,_)=>{if(active is { HasExited:false } p) { try { await p.StandardInput.WriteLineAsync("stop"); await p.StandardInput.FlushAsync(); state.Text="Остановка запрошена"; stop.Enabled=false; } catch(IOException) {} }};
        config.Controls.Add(new Label{AutoSize=true,MaximumSize=new Size(350,0),Text="Режимы и проекты ограничены возможностями текущего CLI. Portable может быть отклонён движком."});
        var events=new Panel{Dock=DockStyle.Fill,Padding=new Padding(10),BackColor=surface};body.Controls.Add(events,1,0);log.BackColor=Color.FromArgb(11,19,27);log.ForeColor=ink;events.Controls.Add(log);var title=Heading("События и диагностика");title.Dock=DockStyle.Top;events.Controls.Add(title);
        Shown+=async (_,_)=>await Guard(LoadProjects); FormClosing+=(_,e)=>{if(busy){e.Cancel=true;MessageBox.Show("Дождитесь завершения операции.");}};
    }
    FlowLayoutPanel Stack()=>new(){Dock=DockStyle.Fill,FlowDirection=FlowDirection.TopDown,WrapContents=false,AutoScroll=true,Padding=new Padding(12),BackColor=surface};
    Label Heading(string s)=>new(){Text=s,AutoSize=true,ForeColor=ink,Margin=new Padding(3,10,3,5)};
    void Add(Control p,string title,Func<Task> run,bool primary=false){var b=new Button{Text=title,Width=210,Height=38,FlatStyle=FlatStyle.Flat,BackColor=primary?green:surface,ForeColor=primary?Color.Black:ink};b.Click+=async (_,_)=>await Guard(run);actions.Add(b);p.Controls.Add(b);}
    void Choose(){using var d=new FolderBrowserDialog();if(d.ShowDialog()==DialogResult.OK)workspace.Text=d.SelectedPath;}
    async Task Guard(Func<Task> run){if(busy)return;busy=true;foreach(var b in actions)b.Enabled=false;projects.Enabled=mode.Enabled=workspace.Enabled=false;try{await run();}catch(Exception e){state.Text="Ошибка";log.AppendText(e.Message+Environment.NewLine);}finally{busy=false;foreach(var b in actions)b.Enabled=true;projects.Enabled=mode.Enabled=workspace.Enabled=true;}}
    async Task<JsonDocument> Invoke(string command,params string[] args){
        var exe=Path.Combine(root,"DrmBuildManager.exe");if(!File.Exists(exe))throw new FileNotFoundException("CLI не найден",exe);
        var info=new ProcessStartInfo(exe){WorkingDirectory=root,UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true,RedirectStandardInput=true};
        info.ArgumentList.Add(command);info.ArgumentList.Add("--json");foreach(var a in args)info.ArgumentList.Add(a);
        using var p=Process.Start(info)??throw new InvalidOperationException("Не удалось запустить CLI");
        var sw=Stopwatch.StartNew();state.Text="Выполняется: "+command;log.AppendText("> "+command+Environment.NewLine);
        active=p;stop.Enabled=command=="build";
        var stdout=p.StandardOutput.ReadToEndAsync();
        var stderr=ReadLive(p.StandardError);
        try { await p.WaitForExitAsync(); await stderr; } finally {active=null;stop.Enabled=false;}
        var output=await stdout;var error="";
        elapsed.Text=sw.Elapsed.ToString(@"hh\:mm\:ss");log.AppendText(output+Environment.NewLine+error+Environment.NewLine);
        var doc=JsonDocument.Parse(output);state.Text=doc.RootElement.TryGetProperty("status",out var s)?s.GetString()??"—":"—";
        if(p.ExitCode!=0){doc.Dispose();throw new InvalidOperationException("CLI exit "+p.ExitCode);}
        return doc;
    }
    async Task ReadLive(StreamReader reader){while(await reader.ReadLineAsync() is string line){log.AppendText(line+Environment.NewLine);if(log.TextLength>200000){log.Select(0,100000);log.SelectedText="";}}}
    async Task LoadProjects(){using var doc=await Invoke("projects","--root",root);projects.Items.Clear();foreach(var p in doc.RootElement.GetProperty("profiles").EnumerateArray())projects.Items.Add(new Project(p.GetProperty("id").GetString()!,p.GetProperty("source_sha").GetString()!));if(projects.Items.Count>0)projects.SelectedIndex=0;}
    async Task Execute(string command){
        if(command=="doctor"){using var d=await Invoke(command);return;}
        if(projects.SelectedItem is not Project p)throw new InvalidOperationException("Выберите проект");
        var args=new List<string>{"--root",root,"--project",p.Id,"--ref",p.Sha};
        if(command!="plan"){if(!Directory.Exists(workspace.Text))throw new InvalidOperationException("Выберите рабочую папку");args.AddRange(new[]{"--workspace",workspace.Text});}
        if(command!="update")args.AddRange(new[]{"--mode",mode.Text});
        using var doc=await Invoke(command,args.ToArray());
        if(doc.RootElement.TryGetProperty("artifacts",out var a))artifacts.Text=a.GetArrayLength().ToString();
    }
    Task History(){var dir=Path.Combine(root,".dbm-runs");log.AppendText(Directory.Exists(dir)?string.Join(Environment.NewLine,Directory.EnumerateFiles(dir,"run.json",SearchOption.AllDirectories))+Environment.NewLine:"История отсутствует"+Environment.NewLine);return Task.CompletedTask;}
}
