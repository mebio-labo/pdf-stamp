using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace PdfStamp;

internal sealed record FieldIssue(string Key, string Reason);
internal sealed record ApiIssue(string Code, string Message, string? Detail = null, FieldIssue[]? Fields = null)
{
    public static ApiIssue Unavailable(int status) =>
        new("RESULT_UNAVAILABLE", $"処理に失敗しました（エラー番号 {status}）。");
}

internal sealed class PdfStampException(ApiIssue issue) : Exception(issue.Message)
{
    public ApiIssue Issue { get; } = issue;
}

public sealed record FontFace(string PostscriptName, string FullName, bool Embeddable);
internal sealed record LibraryWarning(string Code, string Message);
internal sealed record Bounds(double Min, double Max);
internal sealed record SizeValue(long? Percent = null, double? Pt = null);
internal sealed record DefaultWatermark(
    SizeValue Size, string Color, long OpacityPercent, double RotationDeg,
    string Position, double OffsetXMm, double OffsetYMm);
internal sealed record AppLimits(
    Bounds SizePercent, Bounds SizePt, Bounds OpacityPercent, Bounds RotationDeg, Bounds OffsetMm,
    int TextMaxChars, int OwnerPasswordMaxChars);
internal sealed record AppDefaults(DefaultWatermark Watermark, double SizePtInitial, AppLimits Limits);
internal sealed record WatermarkRequest(
    string Text, string FontPostscriptName, SizeValue Size, string Color,
    long OpacityPercent, double RotationDeg, string Position, double OffsetXMm, double OffsetYMm);
internal sealed record ProtectionRequest(string OwnerPassword);
internal sealed record ProcessRequest(
    string InputPath, string OutputPath, bool Overwrite, WatermarkRequest Watermark, ProtectionRequest Protection);

internal sealed partial class PdfStampLibrary
{
    private const string ImportName = "pdfstamp";
    private const uint AbiVersion = 1;
    private static readonly string LibraryPath = Path.Combine(AppContext.BaseDirectory, "bin", "pdfstamp.dll");
    private static readonly Lazy<nint> Library = new(LoadLibrary);
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        RespectRequiredConstructorParameters = true,
    };

    private sealed record Failure(ApiIssue Error);
    private sealed record FontList(FontFace[] Fonts);
    private sealed record Completed(LibraryWarning[] Warnings);
    private readonly record struct Reply(int Status, string? Json);

    static PdfStampLibrary() =>
        NativeLibrary.SetDllImportResolver(typeof(PdfStampLibrary).Assembly,
            (name, _, _) => name == ImportName ? Library.Value : 0);

    private PdfStampLibrary() { }

    public static PdfStampLibrary Open()
    {
        try
        {
            var abi = GetAbiVersion();
            var actual = Marshal.PtrToStringUTF8(GetLibraryVersion());
            var expected = typeof(PdfStampLibrary).Assembly
                .GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion;
            if (abi != AbiVersion || actual != expected || expected is null)
            {
                throw new PdfStampException(new("LIBRARY_VERSION_MISMATCH", "共通ライブラリの版が一致しません。",
                    $"{LibraryPath}\n想定する版: ABI {AbiVersion}、ライブラリ {expected ?? "不明"}\n" +
                    $"実際の版: ABI {abi}、ライブラリ {actual ?? "不明"}"));
            }

            // Fail at startup if a required function is missing, before enabling the form.
            foreach (var symbol in new[] { "pdfstamp_get_defaults", "pdfstamp_list_fonts", "pdfstamp_process", "pdfstamp_free_string" })
                NativeLibrary.GetExport(Library.Value, symbol);
            return new PdfStampLibrary();
        }
        catch (Exception error) when (error is FileNotFoundException or DirectoryNotFoundException)
        {
            throw new PdfStampException(new("LIBRARY_NOT_FOUND", "共通ライブラリが見つかりません。", LibraryPath));
        }
        catch (Exception error) when (error is DllNotFoundException or BadImageFormatException
                                      or EntryPointNotFoundException or IOException or UnauthorizedAccessException)
        {
            throw new PdfStampException(new("LIBRARY_LOAD_FAILED", "共通ライブラリを読み込めません。",
                $"{LibraryPath}\n{error.Message}"));
        }
    }

    private static nint LoadLibrary()
    {
        _ = File.GetAttributes(LibraryPath);
        return NativeLibrary.Load(LibraryPath, typeof(PdfStampLibrary).Assembly,
            DllImportSearchPath.UseDllDirectoryForDependencies | DllImportSearchPath.System32);
    }

    public AppDefaults Defaults()
    {
        var status = GetDefaults(out var result);
        return Require<AppDefaults>(CopyReply(status, result));
    }

    public FontFace[] Fonts()
    {
        var status = ListFonts(out var result);
        return Require<FontList>(CopyReply(status, result)).Fonts.Where(font => font.Embeddable).ToArray();
    }

    public LibraryWarning[] Process(ProcessRequest request)
    {
        var status = ProcessPdf(JsonSerializer.Serialize(request, Json), out var result);
        var reply = CopyReply(status, result);
        if (reply.Status != 0)
            throw FailureFor(reply);

        // A zero status means the output is committed, even if the result JSON is missing.
        return Decode<Completed>(reply.Json)?.Warnings ?? [];
    }

    private static Reply CopyReply(int status, nint result)
    {
        if (result == 0)
            return new Reply(status, null);
        try
        {
            return new Reply(status, Marshal.PtrToStringUTF8(result));
        }
        finally
        {
            FreeString(result);
        }
    }

    private static T Require<T>(Reply reply) where T : class
    {
        if (reply.Status != 0)
            throw FailureFor(reply);
        return Decode<T>(reply.Json) ?? throw new PdfStampException(ApiIssue.Unavailable(reply.Status));
    }

    private static PdfStampException FailureFor(Reply reply) =>
        new(Decode<Failure>(reply.Json)?.Error ?? ApiIssue.Unavailable(reply.Status));

    private static T? Decode<T>(string? value) where T : class
    {
        try
        {
            return value is null ? null : JsonSerializer.Deserialize<T>(value, Json);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    [LibraryImport(ImportName, EntryPoint = "pdfstamp_abi_version")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial uint GetAbiVersion();

    [LibraryImport(ImportName, EntryPoint = "pdfstamp_library_version")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial nint GetLibraryVersion();

    [LibraryImport(ImportName, EntryPoint = "pdfstamp_get_defaults")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int GetDefaults(out nint result);

    [LibraryImport(ImportName, EntryPoint = "pdfstamp_list_fonts")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int ListFonts(out nint result);

    [LibraryImport(ImportName, EntryPoint = "pdfstamp_process", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int ProcessPdf(string request, out nint result);

    [LibraryImport(ImportName, EntryPoint = "pdfstamp_free_string")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial void FreeString(nint result);
}
