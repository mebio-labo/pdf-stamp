using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.UI;

namespace PdfStamp;

public sealed partial class MainWindow : Window
{
    private static readonly CultureInfo Invariant = CultureInfo.InvariantCulture;
    private static readonly Position[] Positions =
    [
        new("top_left", "左上", "↖"), new("top_center", "上中央", "↑"), new("top_right", "右上", "↗"),
        new("middle_left", "左中央", "←"), new("center", "中央", "●"), new("middle_right", "右中央", "→"),
        new("bottom_left", "左下", "↙"), new("bottom_center", "下中央", "↓"), new("bottom_right", "右下", "↘"),
    ];

    private readonly Dictionary<string, ToggleButton> positionButtons = new();
    private readonly Brush errorBrush = new SolidColorBrush(Colors.IndianRed);
    private readonly Brush dropBorderBrush;
    private readonly nint handle;
    private FontFace[] fonts = [];
    private FontFace? font;
    private PdfStampLibrary? library;
    private AppDefaults? defaults;
    private string? inputPath;
    private string? position;
    private bool picking;
    private bool running;

    private sealed record Position(string Key, string Label, string Symbol);

    public MainWindow()
    {
        InitializeComponent();
        dropBorderBrush = InputDrop.BorderBrush;
        PasswordMismatch.Foreground = errorBrush;
        handle = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var workArea = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        AppWindow.Resize(new(Math.Min(760, workArea.Width), Math.Min(900, workArea.Height)));
        CreatePositionButtons();
        BindNumber(SizeBox, SizeSlider);
        BindNumber(OpacityBox, OpacitySlider);
        BindNumber(RotationBox, RotationSlider);
        Root.Loaded += OnLoaded;
    }

    private async void OnLoaded(object sender, RoutedEventArgs e)
    {
        Root.Loaded -= OnLoaded;
        try
        {
            var (opened, initial) = await Task.Run(() =>
            {
                var loaded = PdfStampLibrary.Open();
                return (loaded, loaded.Defaults());
            });
            ApplyDefaults(initial);
            library = opened;
        }
        catch (PdfStampException error)
        {
            ShowIssue(error.Issue);
            return;
        }
        catch (FormatException)
        {
            ShowIssue(ApiIssue.Unavailable(0));
            return;
        }

        try
        {
            fonts = await Task.Run(() => library.Fonts());
            if (fonts.Length == 0)
                FontStatus.Text = "使用できるフォントがありません";
            else
            {
                FontList.ItemsSource = fonts;
                FontStatus.Visibility = Visibility.Collapsed;
                FontButton.Visibility = Visibility.Visible;
            }
        }
        catch (PdfStampException error)
        {
            FontStatus.Text = error.Issue.Message;
            ShowIssue(error.Issue);
        }
        UpdateAvailability();
    }

    private void ApplyDefaults(AppDefaults initial)
    {
        var watermark = initial.Watermark;
        var limits = initial.Limits;
        WatermarkColor.Color = ParseColor(watermark.Color);
        UpdateColor(WatermarkColor.Color);
        SelectPosition(Positions.Single(item => item.Key == watermark.Position));

        SetNumber(OpacityBox, OpacitySlider, limits.OpacityPercent, watermark.OpacityPercent, "%");
        SetNumber(RotationBox, RotationSlider, limits.RotationDeg, watermark.RotationDeg, "度");
        SetNumber(OffsetXBox, null, limits.OffsetMm, watermark.OffsetXMm, "mm");
        SetNumber(OffsetYBox, null, limits.OffsetMm, watermark.OffsetYMm, "mm");
        AutomationProperties.SetHelpText(WatermarkText, $"最大 {limits.TextMaxChars} 文字");
        AutomationProperties.SetHelpText(OwnerPassword, $"最大 {limits.OwnerPasswordMaxChars} 文字");
        defaults = initial;
        SizeMode.SelectedIndex = watermark.Size.Pt.HasValue ? 1 : 0;
        ResetSize();
        Settings.Visibility = Visibility.Visible;
    }

    private static void BindNumber(TextBox box, Slider slider)
    {
        var syncing = false;
        slider.ValueChanged += (_, e) =>
        {
            if (syncing)
                return;
            syncing = true;
            box.Text = FormatNumber(e.NewValue);
            syncing = false;
        };
        box.TextChanged += (_, _) =>
        {
            if (syncing || !TryNumber(box.Text, out var value) || value < slider.Minimum || value > slider.Maximum)
                return;
            syncing = true;
            slider.Value = value;
            syncing = false;
        };
    }

    private static void SetNumber(TextBox box, Slider? slider, Bounds bounds, double value, string unit)
    {
        if (slider is not null)
        {
            slider.Minimum = bounds.Min;
            slider.Maximum = bounds.Max;
            slider.StepFrequency = 1;
        }
        box.Text = FormatNumber(value);
        AutomationProperties.SetHelpText(box, $"{FormatNumber(bounds.Min)} から {FormatNumber(bounds.Max)} {unit}");
    }

    private static string FormatNumber(double value) => value.ToString("G", Invariant);

    private static bool TryNumber(string value, out double number) =>
        double.TryParse(value, NumberStyles.Float, Invariant, out number) && double.IsFinite(number);

    private void OnSizeModeChanged(object sender, SelectionChangedEventArgs e) => ResetSize();

    private void ResetSize()
    {
        if (defaults is not { } initial)
            return;
        var points = SizeMode.SelectedIndex == 1;
        SizeSlider.Visibility = SizeHint.Visibility = points ? Visibility.Collapsed : Visibility.Visible;
        SizeUnit.Text = points ? "pt" : "%";
        if (points)
            SetNumber(SizeBox, null, initial.Limits.SizePt, initial.SizePtInitial, "pt");
        else
            SetNumber(SizeBox, SizeSlider, initial.Limits.SizePercent,
                initial.Watermark.Size.Percent ?? (long)initial.Limits.SizePercent.Max, "%");
    }

    private static Color ParseColor(string hex)
    {
        var rgb = uint.Parse(hex.AsSpan(1), NumberStyles.HexNumber, Invariant);
        return Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
    }

    private void OnColorChanged(ColorPicker sender, ColorChangedEventArgs args) => UpdateColor(args.NewColor);

    private void UpdateColor(Color color)
    {
        if (ColorSwatch is null || ColorCode is null)
            return;
        ColorSwatch.Background = new SolidColorBrush(color);
        ColorCode.Text = $"#{color.R:X2}{color.G:X2}{color.B:X2}";
    }

    private void CreatePositionButtons()
    {
        for (var index = 0; index < 3; index++)
        {
            PositionGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            PositionGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        }

        for (var index = 0; index < Positions.Length; index++)
        {
            var item = Positions[index];
            var button = new ToggleButton { Content = item.Symbol, Width = 38, Height = 32, Padding = new Thickness(0) };
            AutomationProperties.SetName(button, item.Label);
            ToolTipService.SetToolTip(button, item.Label);
            button.Click += (_, _) => SelectPosition(item);
            Grid.SetRow(button, index / 3);
            Grid.SetColumn(button, index % 3);
            PositionGrid.Children.Add(button);
            positionButtons.Add(item.Key, button);
        }
    }

    private void SelectPosition(Position item)
    {
        if (position is not null)
            positionButtons[position].IsChecked = false;
        position = item.Key;
        positionButtons[position].IsChecked = true;
        PositionName.Text = item.Label;
    }

    private void OnFontSearch(object sender, TextChangedEventArgs e)
    {
        if (FontList is null || NoMatchingFonts is null)
            return;
        var query = FontSearch.Text.Trim();
        var matches = query.Length == 0 ? fonts : fonts.Where(item =>
            item.FullName.Contains(query, StringComparison.CurrentCultureIgnoreCase) ||
            item.PostscriptName.Contains(query, StringComparison.OrdinalIgnoreCase)).ToArray();
        FontList.ItemsSource = matches;
        NoMatchingFonts.Visibility = matches.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnFontChosen(object sender, ItemClickEventArgs e)
    {
        if (running || picking || e.ClickedItem is not FontFace selected)
            return;
        font = selected;
        FontButton.Content = selected.FullName;
        FontButton.Flyout.Hide();
        UpdateAvailability();
    }

    private void OnChooseInput(object sender, RoutedEventArgs e)
    {
        if (running || picking)
            return;
        picking = true;
        UpdateAvailability();
        try
        {
            if (FileDialogs.PickInput(handle) is { } path)
                AcceptInput(path);
        }
        catch (COMException error)
        {
            ShowIssue(ApiIssue.Unavailable(error.HResult) with { Detail = error.Message });
        }
        finally
        {
            picking = false;
            UpdateAvailability();
        }
    }

    private void AcceptInput(string path)
    {
        if (!Path.IsPathFullyQualified(path) || !Path.GetExtension(path).Equals(".pdf", StringComparison.OrdinalIgnoreCase))
            return;
        inputPath = path;
        InputPathText.Text = path;
        UpdateAvailability();
    }

    private void OnDragOver(object sender, DragEventArgs e)
    {
        e.AcceptedOperation = !running && !picking && e.DataView.Contains(StandardDataFormats.StorageItems)
            ? DataPackageOperation.Copy : DataPackageOperation.None;
        e.Handled = true;
    }

    private async void OnDrop(object sender, DragEventArgs e)
    {
        if (running || picking || !e.DataView.Contains(StandardDataFormats.StorageItems))
            return;
        var deferral = e.GetDeferral();
        e.Handled = true;
        try
        {
            var items = await e.DataView.GetStorageItemsAsync();
            if (!running && !picking && items.Count == 1 && items[0] is StorageFile file)
                AcceptInput(file.Path);
        }
        catch (COMException)
        {
            // Some virtual drag sources cannot provide a file-system path.
        }
        finally
        {
            deferral.Complete();
        }
    }

    private bool PasswordsDiffer => OwnerPassword.Password != ConfirmPassword.Password;

    private void OnPasswordChanged(object sender, RoutedEventArgs e)
    {
        if (ConfirmPassword is null || RunButton is null || PasswordMismatch is null)
            return;
        UpdateAvailability();
    }

    private void UpdateAvailability()
    {
        PasswordMismatch.Visibility = PasswordsDiffer ? Visibility.Visible : Visibility.Collapsed;
        if (PasswordsDiffer)
            ConfirmPassword.BorderBrush = errorBrush;
        else
            ConfirmPassword.ClearValue(Control.BorderBrushProperty);
        Form.IsEnabled = !running && !picking;
        RunButton.IsEnabled = Form.IsEnabled && library is not null && defaults is not null &&
            inputPath is not null && font is not null && !PasswordsDiffer;
        BusyStatus.Visibility = running ? Visibility.Visible : Visibility.Collapsed;
        Progress.IsActive = running;
    }

    private async void OnRun(object sender, RoutedEventArgs e)
    {
        if (!RunButton.IsEnabled || library is not { } opened || inputPath is not { } input || font is not { } selected)
            return;
        if (!TryWatermark(selected, out var watermark))
            return;

        picking = true;
        UpdateAvailability();
        try
        {
            var output = FileDialogs.PickOutput(handle, input);
            if (output is null)
                return;

            // The native dialog confirms replacement before returning a path.
            var overwrite = FileDialogs.Exists(output);
            var request = new ProcessRequest(input, output, overwrite, watermark, new(OwnerPassword.Password));
            running = true;
            ClearResult();
            UpdateAvailability();
            var warnings = await Task.Run(() => opened.Process(request));
            ShowSuccess(output, warnings);
        }
        catch (PdfStampException error)
        {
            ShowIssue(error.Issue);
        }
        catch (COMException error)
        {
            ShowIssue(ApiIssue.Unavailable(error.HResult) with { Detail = error.Message });
        }
        finally
        {
            picking = running = false;
            UpdateAvailability();
        }
    }

    private bool TryWatermark(FontFace selected, out WatermarkRequest watermark)
    {
        var errors = new List<FieldIssue>();
        const string numberError = "数値の形式を確認してください。";
        long Integer(TextBox box, string key)
        {
            if (long.TryParse(box.Text, NumberStyles.Integer, Invariant, out var value))
                return value;
            errors.Add(new(key, numberError));
            return 0;
        }
        double Number(TextBox box, string key)
        {
            if (TryNumber(box.Text, out var value))
                return value;
            errors.Add(new(key, numberError));
            return 0;
        }

        var size = SizeMode.SelectedIndex == 1
            ? new SizeValue(Pt: Number(SizeBox, "watermark.size.pt"))
            : new SizeValue(Percent: Integer(SizeBox, "watermark.size.percent"));
        watermark = new(WatermarkText.Text, selected.PostscriptName, size, ColorCode.Text,
            Integer(OpacityBox, "watermark.opacity_percent"), Number(RotationBox, "watermark.rotation_deg"),
            position!, Number(OffsetXBox, "watermark.offset_x_mm"), Number(OffsetYBox, "watermark.offset_y_mm"));
        if (errors.Count == 0)
            return true;

        ShowIssue(new("INVALID_ARGUMENTS", "入力の形式を確認してください。", Fields: errors.ToArray()));
        return false;
    }

    private void ClearResult()
    {
        ResultBody.Children.Clear();
        Result.Visibility = Visibility.Collapsed;
        foreach (var control in new Control[] { WatermarkText, FontButton, SizeBox, OpacityBox, RotationBox, OffsetXBox, OffsetYBox, OwnerPassword })
            control.ClearValue(Control.BorderBrushProperty);
        InputDrop.BorderBrush = dropBorderBrush;
    }

    private void BeginResult()
    {
        ClearResult();
        Result.Visibility = Visibility.Visible;
    }

    private void ShowIssue(ApiIssue issue)
    {
        BeginResult();
        ResultBody.Children.Add(ResultText(issue.Message, errorBrush));
        if (issue.Fields is { Length: > 0 } fields)
        {
            foreach (var field in fields)
            {
                var control = field.Key switch
                {
                    "watermark.text" => (Control?)WatermarkText,
                    "watermark.font_postscript_name" => FontButton,
                    "watermark.size.percent" or "watermark.size.pt" => SizeBox,
                    "watermark.opacity_percent" => OpacityBox,
                    "watermark.rotation_deg" => RotationBox,
                    "watermark.offset_x_mm" => OffsetXBox,
                    "watermark.offset_y_mm" => OffsetYBox,
                    "protection.owner_password" => OwnerPassword,
                    _ => null,
                };
                if (control is not null)
                {
                    control.BorderBrush = errorBrush;
                    ResultBody.Children.Add(ResultText($"{AutomationProperties.GetName(control)}  {field.Reason}"));
                }
                else
                {
                    if (field.Key == "input_path")
                        InputDrop.BorderBrush = errorBrush;
                    ResultBody.Children.Add(ResultText(field.Reason));
                }
            }
        }
        else
        {
            ResultBody.Children.Add(new Expander
            {
                Header = "詳細",
                Content = ResultText(issue.Detail is null ? issue.Code : $"{issue.Code}\n{issue.Detail}"),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
            });
        }
        ScrollToResult();
    }

    private void ShowSuccess(string output, LibraryWarning[] warnings)
    {
        BeginResult();
        ResultBody.Children.Add(ResultText("完了しました"));
        ResultBody.Children.Add(ResultText(output));
        var reveal = new Button { Content = "エクスプローラーで表示" };
        reveal.Click += (_, _) =>
        {
            var start = new ProcessStartInfo("explorer.exe", $"/select,\"{output}\"") { UseShellExecute = false };
            try
            {
                Process.Start(start)?.Dispose();
            }
            catch (System.ComponentModel.Win32Exception error)
            {
                ResultBody.Children.Add(ResultText(error.Message, errorBrush));
            }
        };
        ResultBody.Children.Add(reveal);
        foreach (var warning in warnings)
            ResultBody.Children.Add(ResultText(warning.Message));
        ScrollToResult();
    }

    private void ScrollToResult()
    {
        Result.UpdateLayout();
        Result.StartBringIntoView();
    }

    private static TextBlock ResultText(string text, Brush? foreground = null)
    {
        var block = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
        if (foreground is not null)
            block.Foreground = foreground;
        return block;
    }
}
