// WBS Mail — мастер установки (WPF, Liquid Glass, шрифт ANS, палитра аметист/бирюза).
// Одноэкранный мастер: слева фирменный знак, справа папка, ярлыки, лицензия; затем прогресс и «Готово».
// Внутри — подписанный NSIS-установщик Tauri, дописанный в конец exe: [payload][int64 size][WBSMAIL1].
// Тихий режим (/S, /P, /passive) для автообновления: без окна, payload запускается с /S и теми же флагами.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

namespace WbsMailSetup
{
    static class Program
    {
        const string MAGIC = "WBSMAIL1";
        static readonly string VERSION = typeof(Program).Assembly.GetName().Version.ToString(3);
        const string EXE_NAME = "wbs-mail-desktop.exe";
        const string SHORTCUT_NAME = "WBS Mail.lnk";
        const string UNINSTALL_KEY = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\WBS Mail";

        static Window _w;
        static long _payloadOff = -1, _payloadLen = 0;
        static string _payloadFile;
        static bool _installing = false;
        static bool _wantDesktop = true, _wantStart = true;
        static string _installDir;

        static Grid _formHost, _progressHost, _doneHost, _licLayer;
        static Button _btnMin, _btnX, _btnBrowse, _btnReadLic, _btnInstall, _btnClose, _btnRun, _btnFinish, _btnLicOk, _btnLicCloseX;
        static ToggleButton _tglAccept, _chkDesktop, _chkStart;
        static TextBlock _txtLic, _lblPct, _lblStatus, _lblDoneInfo, _tbSize, _tbVersion, _tbHint;
        static TextBox _txtPath;
        static Border _barFill, _barTrack;
        static FrameworkElement _headHost;
        static Grid _logoCanvas;
        static ScaleTransform _logoPulse, _doneScale;
        static UIElement _logoGlow;

        [STAThread]
        static int Main(string[] args)
        {
            bool hasPayload = FindPayload();
            if (IsSilent(args))
            {
                if (!hasPayload) return 3;
                return RunSilent(args);
            }

            try
            {
                var app = new Application();
                app.ShutdownMode = ShutdownMode.OnMainWindowClose;
                Stream xs = Assembly.GetExecutingAssembly().GetManifestResourceStream("Installer.xaml");
                _w = (Window)System.Windows.Markup.XamlReader.Load(xs);

                ApplyFont();
                Bind();
                LoadResources();

                _w.Loaded += (s, e) => { StartLogoLoop(); FadeIn(_formHost); };

                if (!hasPayload)
                {
                    MessageBox.Show(_w, "Файл установщика повреждён: не найден встроенный установщик WBS Mail.", "WBS Mail",
                        MessageBoxButton.OK, MessageBoxImage.Error);
                    return 3;
                }

                app.Run(_w);
                return 0;
            }
            catch (Exception ex)
            {
                Log("startup failed: " + ex);
                MessageBox.Show("Не удалось запустить мастер установки WBS Mail:\n" + ex.Message, "WBS Mail",
                    MessageBoxButton.OK, MessageBoxImage.Error);
                return 2;
            }
        }

        static bool IsSilent(string[] args)
        {
            foreach (string a in args)
            {
                if (a.Equals("/S", StringComparison.OrdinalIgnoreCase)
                    || a.Equals("/P", StringComparison.OrdinalIgnoreCase)
                    || a.Equals("/passive", StringComparison.OrdinalIgnoreCase)
                    || a.Equals("/quiet", StringComparison.OrdinalIgnoreCase))
                    return true;
            }
            return false;
        }

        static T F<T>(string name) where T : class
        {
            return _w.FindName(name) as T;
        }

        static void Bind()
        {
            _formHost = F<Grid>("formHost");
            _progressHost = F<Grid>("progressHost");
            _doneHost = F<Grid>("doneHost");
            _licLayer = F<Grid>("licLayer");
            _btnMin = F<Button>("btnMin");
            _btnX = F<Button>("btnX");
            _btnBrowse = F<Button>("btnBrowse");
            _btnReadLic = F<Button>("btnReadLic");
            _btnInstall = F<Button>("btnInstall");
            _btnClose = F<Button>("btnClose");
            _btnRun = F<Button>("btnRun");
            _btnFinish = F<Button>("btnFinish");
            _btnLicOk = F<Button>("btnLicOk");
            _btnLicCloseX = F<Button>("btnLicCloseX");
            _tglAccept = F<ToggleButton>("tglAccept");
            _chkDesktop = F<ToggleButton>("chkDesktop");
            _chkStart = F<ToggleButton>("chkStart");
            _txtPath = F<TextBox>("txtPath");
            _txtLic = F<TextBlock>("txtLic");
            _barFill = F<Border>("barFill");
            _barTrack = F<Border>("barTrack");
            _lblPct = F<TextBlock>("lblPct");
            _lblStatus = F<TextBlock>("lblStatus");
            _lblDoneInfo = F<TextBlock>("lblDoneInfo");
            _tbSize = F<TextBlock>("tbSize");
            _tbVersion = F<TextBlock>("tbVersion");
            _tbHint = F<TextBlock>("tbHint");
            _headHost = F<FrameworkElement>("headHost");
            _logoCanvas = F<Grid>("logoCanvas");
            _logoPulse = F<ScaleTransform>("logoPulse");
            _logoGlow = F<UIElement>("logoGlow");
            _doneScale = F<ScaleTransform>("doneScale");

            var brand = F<Image>("logoImage");
            if (brand != null) brand.Source = LoadBitmap("brand.png");

            _txtPath.Text = DefaultInstallDir();
            _tbVersion.Text = "Windows x64 · " + VERSION;

            _btnMin.Click += (s, e) => _w.WindowState = WindowState.Minimized;
            _btnX.Click += (s, e) => { if (!_installing) _w.Close(); };
            _btnClose.Click += (s, e) => { if (!_installing) _w.Close(); };
            _headHost.MouseLeftButtonDown += (s, e) => { try { _w.DragMove(); } catch { } };
            _tglAccept.Checked += (s, e) => UpdateButtons();
            _tglAccept.Unchecked += (s, e) => UpdateButtons();
            _btnReadLic.Click += (s, e) => ShowLicense(true);
            _btnLicOk.Click += (s, e) => ShowLicense(false);
            _btnLicCloseX.Click += (s, e) => ShowLicense(false);
            _licLayer.MouseLeftButtonDown += (s, e) => { if (e.OriginalSource == _licLayer) ShowLicense(false); };
            _btnBrowse.Click += (s, e) => Browse();
            _btnInstall.Click += (s, e) => StartInstall();
            _txtPath.TextChanged += (s, e) => UpdateButtons();
            _btnFinish.Click += (s, e) => _w.Close();
            _btnRun.Click += (s, e) =>
            {
                try
                {
                    string exe = Path.Combine(_installDir, EXE_NAME);
                    if (!File.Exists(exe))
                    {
                        MessageBox.Show(_w, "Не найден файл программы: " + exe, "WBS Mail",
                            MessageBoxButton.OK, MessageBoxImage.Warning);
                        return;
                    }
                    Process.Start(new ProcessStartInfo(exe) { WorkingDirectory = _installDir });
                }
                catch (Exception ex) { Log("Run failed: " + ex.Message); }
                _w.Close();
            };

            UpdateButtons();
        }

        static string DefaultInstallDir()
        {
            try
            {
                using (var k = Registry.CurrentUser.OpenSubKey(UNINSTALL_KEY))
                {
                    if (k != null)
                    {
                        object v = k.GetValue("InstallLocation");
                        string p = (v as string ?? "").Trim().Trim('"');
                        if (p.Length > 3 && Path.IsPathRooted(p)) return p;
                    }
                }
            }
            catch { }
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            return Path.Combine(local, "WBS Mail");
        }

        static void Log(string s)
        {
            try
            {
                string p = Path.Combine(Path.GetTempPath(), "wbs-mail-setup.log");
                File.AppendAllText(p, DateTime.Now.ToString("HH:mm:ss") + " " + s + Environment.NewLine);
            }
            catch { }
        }

        static void LoadResources()
        {
            try
            {
                using (Stream ls = Assembly.GetExecutingAssembly().GetManifestResourceStream("LICENSE.txt"))
                using (var r = new StreamReader(ls, Encoding.UTF8))
                    _txtLic.Text = r.ReadToEnd();
            }
            catch { _txtLic.Text = "WBS Mail — лицензия MIT. Copyright (c) 2026 WopBlockStudio (WBS)."; }
        }

        static bool FindPayload()
        {
            try
            {
                string self = Assembly.GetExecutingAssembly().Location;
                using (var fs = new FileStream(self, FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    long len = fs.Length;
                    if (len < 64) return false;
                    fs.Seek(-16, SeekOrigin.End);
                    var buf = new byte[16];
                    fs.Read(buf, 0, 16);
                    string magic = Encoding.ASCII.GetString(buf, 8, 8);
                    if (magic != MAGIC) return false;
                    long size = BitConverter.ToInt64(buf, 0);
                    if (size <= 0 || size > len - 16) return false;
                    _payloadLen = size;
                    _payloadOff = len - 16 - size;
                    return true;
                }
            }
            catch { return false; }
        }

        static string ExtractPayload()
        {
            string dir = Path.Combine(Path.GetTempPath(), "wbs-mail-setup");
            Directory.CreateDirectory(dir);
            string dst = Path.Combine(dir, "payload-" + Guid.NewGuid().ToString("N") + ".exe");
            using (var fs = new FileStream(Assembly.GetExecutingAssembly().Location, FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                fs.Position = _payloadOff;
                using (var os = new FileStream(dst, FileMode.Create, FileAccess.Write, FileShare.None, 65536))
                {
                    var buf = new byte[65536];
                    long left = _payloadLen;
                    while (left > 0)
                    {
                        int want = (int)Math.Min(buf.Length, left);
                        int n = fs.Read(buf, 0, want);
                        if (n <= 0) throw new IOException("Не удалось прочитать встроенный установщик.");
                        os.Write(buf, 0, n);
                        left -= n;
                    }
                }
            }
            return dst;
        }

        static void CleanupPayload(string path)
        {
            if (string.IsNullOrEmpty(path)) return;
            for (int i = 0; i < 6; i++)
            {
                try
                {
                    if (File.Exists(path)) File.Delete(path);
                    return;
                }
                catch { Thread.Sleep(180); }
            }
            Log("CleanupPayload failed: " + path);
        }

        static string QuoteArg(string a)
        {
            if (string.IsNullOrEmpty(a)) return "\"\"";
            if (a.IndexOfAny(new[] { ' ', '\t', '"' }) < 0) return a;
            return "\"" + a.Replace("\"", "\\\"") + "\"";
        }

        // Тихий режим для автообновления Tauri: /P /UPDATE /R /ARGS ... или /S.
        // Внутренний NSIS всегда запускаем с /S, чтобы не показывать классическое синее окно.
        static int RunSilent(string[] args)
        {
            string payload = null;
            try
            {
                payload = ExtractPayload();
                var forward = new List<string>();
                string dArg = null;
                for (int i = 0; i < args.Length; i++)
                {
                    string a = args[i];
                    if (a.StartsWith("/D=", StringComparison.OrdinalIgnoreCase))
                    {
                        string raw = string.Join(" ", args, i, args.Length - i);
                        dArg = raw.Substring(3).Trim().Trim('"');
                        break;
                    }
                    if (a.Equals("/S", StringComparison.OrdinalIgnoreCase)
                        || a.Equals("/P", StringComparison.OrdinalIgnoreCase)
                        || a.Equals("/passive", StringComparison.OrdinalIgnoreCase)
                        || a.Equals("/quiet", StringComparison.OrdinalIgnoreCase))
                        continue;
                    forward.Add(a);
                }
                var sb = new StringBuilder("/S");
                foreach (string a in forward)
                {
                    sb.Append(' ');
                    sb.Append(QuoteArg(a));
                }
                if (!string.IsNullOrEmpty(dArg)) sb.Append(" /D=").Append(dArg);
                string nsisArgs = sb.ToString();
                Log("silent: " + nsisArgs);
                var psi = new ProcessStartInfo(payload, nsisArgs)
                {
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    WorkingDirectory = Path.GetTempPath()
                };
                using (var p = Process.Start(psi))
                {
                    p.WaitForExit();
                    int code = p.ExitCode;
                    Log("silent payload exit=" + code);
                    return code;
                }
            }
            catch (Exception ex)
            {
                Log("silent failed: " + ex);
                return 1;
            }
            finally
            {
                CleanupPayload(payload);
            }
        }

        // Фирменный шрифт ANS: распаковываем из ресурса во временную папку и подключаем
        // как файловую коллекцию (file:///.../ → Fonts.GetFontFamilies), с проверкой имени семейства.
        static void ApplyFont()
        {
            try
            {
                string dir = Path.Combine(Path.GetTempPath(), "wbs-mail-setup");
                Directory.CreateDirectory(dir);
                string dst = Path.Combine(dir, "ANS-Regular.otf");
                using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream("fonts/ANS-Regular.otf"))
                {
                    if (s == null) { Log("ApplyFont: resource fonts/ANS-Regular.otf not found"); return; }
                    using (var f = File.Create(dst)) s.CopyTo(f);
                }
                var baseUri = new Uri("file:///" + dir.Replace('\\', '/').TrimEnd('/') + "/");
                foreach (FontFamily f in Fonts.GetFontFamilies(baseUri))
                {
                    foreach (string name in f.FamilyNames.Values)
                    {
                        if (string.Equals(name, "ANS", StringComparison.OrdinalIgnoreCase))
                        {
                            _w.FontFamily = new FontFamily(baseUri, "./#" + name);
                            Log("ApplyFont: ANS loaded from " + dst);
                            return;
                        }
                    }
                }
                Log("ApplyFont: ANS family not found in " + dst);
            }
            catch (Exception ex) { Log("ApplyFont: " + ex.Message); }
        }

        static BitmapImage LoadBitmap(string res)
        {
            try
            {
                using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream(res))
                {
                    if (s == null) return null;
                    var bmp = new BitmapImage();
                    bmp.BeginInit();
                    bmp.CacheOption = BitmapCacheOption.OnLoad;
                    bmp.StreamSource = s;
                    bmp.EndInit();
                    bmp.Freeze();
                    return bmp;
                }
            }
            catch { return null; }
        }

        static void KF(DoubleAnimationUsingKeyFrames a, int ms, double v, IEasingFunction ease = null)
        {
            if (ease == null) a.KeyFrames.Add(new LinearDoubleKeyFrame(v, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms))));
            else a.KeyFrames.Add(new EasingDoubleKeyFrame(v, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms))) { EasingFunction = ease });
        }

        // Фирменный знак: мягкое «дыхание» с лёгким импульсом в начале цикла и свечение позади.
        static void StartLogoLoop()
        {
            int total = 5200;
            var scale = new DoubleAnimationUsingKeyFrames { Duration = TimeSpan.FromMilliseconds(total), RepeatBehavior = RepeatBehavior.Forever };
            KF(scale, 0, 0.86);
            KF(scale, 520, 0.86);
            KF(scale, 1120, 1.045, new CubicEase { EasingMode = EasingMode.EaseOut });
            KF(scale, 1540, 1.0, new QuadraticEase { EasingMode = EasingMode.EaseInOut });
            KF(scale, 3200, 1.032, new QuadraticEase { EasingMode = EasingMode.EaseInOut });
            KF(scale, 4300, 1.0, new QuadraticEase { EasingMode = EasingMode.EaseInOut });
            KF(scale, total, 1.0);
            _logoPulse.BeginAnimation(ScaleTransform.ScaleXProperty, scale);
            _logoPulse.BeginAnimation(ScaleTransform.ScaleYProperty, scale);

            var glow = new DoubleAnimationUsingKeyFrames { Duration = TimeSpan.FromMilliseconds(total), RepeatBehavior = RepeatBehavior.Forever };
            KF(glow, 0, 0.32);
            KF(glow, 1120, 0.82, new QuadraticEase { EasingMode = EasingMode.EaseOut });
            KF(glow, 2100, 0.5, new QuadraticEase { EasingMode = EasingMode.EaseInOut });
            KF(glow, 3200, 0.72, new QuadraticEase { EasingMode = EasingMode.EaseInOut });
            KF(glow, 4300, 0.5);
            KF(glow, total, 0.32);
            _logoGlow.BeginAnimation(UIElement.OpacityProperty, glow);
        }

        static void FadeIn(FrameworkElement el)
        {
            el.Opacity = 0;
            el.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(240)));
        }

        static void ShowLicense(bool show)
        {
            if (show)
            {
                _licLayer.Visibility = Visibility.Visible;
                FadeIn(_licLayer);
            }
            else _licLayer.Visibility = Visibility.Collapsed;
        }

        static bool ValidPath(string p, out string full)
        {
            full = null;
            p = (p ?? "").Trim().Trim('"');
            if (p.Length < 4 || !Path.IsPathRooted(p)) return false;
            if (p.IndexOfAny(new[] { '*', '?', '<', '>', '|' }) >= 0) return false;
            try
            {
                full = Path.GetFullPath(p).TrimEnd('\\', '/');
                string root = Path.GetPathRoot(full).TrimEnd('\\', '/');
                return full.Length > root.Length;
            }
            catch { return false; }
        }

        static void UpdateButtons()
        {
            bool acc = _tglAccept.IsChecked == true;
            string full;
            bool valid = ValidPath(_txtPath.Text, out full);
            _btnInstall.IsEnabled = acc && valid && !_installing;
            _btnInstall.ToolTip = acc ? null : "Сначала примите условия лицензии";
            if (_tbHint != null)
            {
                if (!valid) _tbHint.Text = "Укажите папку установки";
                else if (!acc) _tbHint.Text = "Примите условия лицензии, чтобы установить WBS Mail.";
                else _tbHint.Text = "";
            }
        }

        static void Browse()
        {
            using (var dlg = new System.Windows.Forms.FolderBrowserDialog())
            {
                dlg.Description = "Куда установить WBS Mail";
                dlg.ShowNewFolderButton = true;
                string cur = _txtPath.Text.Trim().Trim('"');
                if (Directory.Exists(cur)) dlg.SelectedPath = cur;
                else
                {
                    string parent = null;
                    try { parent = Path.GetDirectoryName(cur); } catch { }
                    if (!string.IsNullOrEmpty(parent) && Directory.Exists(parent)) dlg.SelectedPath = parent;
                }
                if (dlg.ShowDialog() == System.Windows.Forms.DialogResult.OK)
                {
                    string leaf = Path.GetFileName(dlg.SelectedPath.TrimEnd('\\', '/'));
                    _txtPath.Text = string.Equals(leaf, "WBS Mail", StringComparison.OrdinalIgnoreCase)
                        ? dlg.SelectedPath.TrimEnd('\\', '/')
                        : Path.Combine(dlg.SelectedPath, "WBS Mail");
                    UpdateButtons();
                }
            }
        }

        static void StartInstall()
        {
            string full;
            if (!ValidPath(_txtPath.Text, out full))
            {
                UpdateButtons();
                return;
            }
            _installDir = full;
            _wantDesktop = _chkDesktop.IsChecked == true;
            _wantStart = _chkStart.IsChecked == true;
            _installing = true;
            _formHost.Visibility = Visibility.Collapsed;
            _progressHost.Visibility = Visibility.Visible;
            FadeIn(_progressHost);
            _lblPct.Text = "0%";
            _lblStatus.Text = "Подготовка файлов…";
            _barFill.Width = 0;

            Task.Run(() =>
            {
                var swTotal = Stopwatch.StartNew();
                string payload = null;
                try
                {
                    Report(4, "Подготовка файлов…");
                    payload = ExtractPayload();
                    Directory.CreateDirectory(_installDir);

                    // Если оба ярлыка включены — их создаёт сам NSIS (с AppUserModelID).
                    // Если пользователь что-то отключил — NSIS не создаёт ярлыки, делаем сами.
                    bool bothShortcuts = _wantDesktop && _wantStart;
                    string args = "/S " + (bothShortcuts ? "" : "/NS ") + "/D=" + _installDir;
                    Log("interactive payload args: " + args);
                    var psi = new ProcessStartInfo(payload, args)
                    {
                        UseShellExecute = false,
                        CreateNoWindow = true,
                        WorkingDirectory = Path.GetTempPath()
                    };
                    int code = -1;
                    using (var p = Process.Start(psi))
                    {
                        while (!p.WaitForExit(70))
                        {
                            double t = swTotal.Elapsed.TotalMilliseconds;
                            double pct = 4 + 86 * (1 - Math.Exp(-t / 1100.0));
                            Report(pct, StatusFor(pct));
                        }
                        p.WaitForExit();
                        code = p.ExitCode;
                    }
                    if (code != 0)
                        throw new Exception("Установщик завершился с кодом " + code + ". Попробуйте ещё раз или выберите другую папку.");
                    if (!File.Exists(Path.Combine(_installDir, EXE_NAME)))
                        throw new Exception("После установки не найден файл " + EXE_NAME + " в папке " + _installDir + ".");

                    Report(94, "Создание ярлыков…");
                    ApplyShortcuts(bothShortcuts);

                    long minMs = 1600;
                    long left = minMs - swTotal.ElapsedMilliseconds;
                    if (left > 0) Thread.Sleep((int)left);

                    Report(100, "Готово");
                    Log("interactive install ok: " + _installDir);
                    _w.Dispatcher.Invoke((Action)(() =>
                    {
                        _installing = false;
                        _lblDoneInfo.Text = "WBS Mail " + VERSION + " установлен. При первом запуске нужно принять условия — это займёт полминуты.";
                        _progressHost.Visibility = Visibility.Collapsed;
                        _doneHost.Visibility = Visibility.Visible;
                        FadeIn(_doneHost);
                        var pop = new DoubleAnimation(0.4, 1, TimeSpan.FromMilliseconds(460))
                        {
                            EasingFunction = new ElasticEase { Oscillations = 1, Springiness = 7, EasingMode = EasingMode.EaseOut }
                        };
                        _doneScale.BeginAnimation(ScaleTransform.ScaleXProperty, pop);
                        _doneScale.BeginAnimation(ScaleTransform.ScaleYProperty, pop);
                    }));
                }
                catch (Exception ex)
                {
                    Log("interactive install failed: " + ex);
                    _w.Dispatcher.Invoke((Action)(() =>
                    {
                        _installing = false;
                        _progressHost.Visibility = Visibility.Collapsed;
                        _formHost.Visibility = Visibility.Visible;
                        MessageBox.Show(_w, "Не удалось установить WBS Mail:\n" + ex.Message, "WBS Mail",
                            MessageBoxButton.OK, MessageBoxImage.Error);
                        UpdateButtons();
                    }));
                }
                finally
                {
                    CleanupPayload(payload);
                }
            });
        }

        static string StatusFor(double pct)
        {
            if (pct < 26) return "Распаковка файлов…";
            if (pct < 62) return "Копирование программы…";
            if (pct < 86) return "Создание ярлыков…";
            return "Регистрация в системе…";
        }

        static void Report(double pct, string txt)
        {
            try
            {
                _w.Dispatcher.BeginInvoke((Action)(() => SetProgress(pct, txt)));
            }
            catch { }
        }

        static void SetProgress(double pct, string txt)
        {
            double max = _barTrack != null ? _barTrack.ActualWidth : 0;
            if (max <= 10) max = 520;
            _barFill.Width = Math.Max(0, Math.Min(max - 2, (pct / 100.0) * (max - 2)));
            _lblPct.Text = ((int)Math.Round(pct)) + "%";
            if (!string.IsNullOrEmpty(txt)) _lblStatus.Text = txt;
        }

        static void ApplyShortcuts(bool bothCreatedByNsis)
        {
            string exe = Path.Combine(_installDir, EXE_NAME);
            string desktop = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), SHORTCUT_NAME);
            string start = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), SHORTCUT_NAME);
            if (bothCreatedByNsis)
            {
                Log("shortcuts nsis: desktop=" + File.Exists(desktop) + " start=" + File.Exists(start));
                return;
            }
            try { if (File.Exists(desktop)) File.Delete(desktop); } catch (Exception ex) { Log("delete desktop lnk: " + ex.Message); }
            try { if (File.Exists(start)) File.Delete(start); } catch (Exception ex) { Log("delete start lnk: " + ex.Message); }
            Type t = Type.GetTypeFromProgID("WScript.Shell");
            dynamic shell = Activator.CreateInstance(t);
            if (_wantDesktop) MakeLnk(shell, desktop, exe);
            if (_wantStart) MakeLnk(shell, start, exe);
            Log("shortcuts custom: desktop=" + File.Exists(desktop) + " start=" + File.Exists(start));
        }

        static void MakeLnk(dynamic shell, string path, string exe)
        {
            try
            {
                dynamic sc = shell.CreateShortcut(path);
                sc.TargetPath = exe;
                sc.WorkingDirectory = Path.GetDirectoryName(exe);
                sc.IconLocation = exe + ",0";
                sc.Description = "WBS Mail — письма разных ящиков в одном окне";
                sc.Save();
            }
            catch (Exception ex) { Log("MakeLnk " + path + ": " + ex.Message); }
        }
    }
}
