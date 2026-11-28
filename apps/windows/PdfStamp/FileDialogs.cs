using System.Runtime.InteropServices;

namespace PdfStamp;

internal static partial class FileDialogs
{
    private const int Cancelled = unchecked((int)0x800704C7);
    private const uint FileSystemPath = 0x80058000;
    private static readonly Guid ShellItemId = typeof(IShellItem).GUID;

    public static string? PickInput(nint owner) => Pick(owner, null);

    public static string? PickOutput(nint owner, string inputPath) => Pick(owner, inputPath);

    public static bool Exists(string path) => GetFileAttributes(path) != uint.MaxValue;

    private static string? Pick(nint owner, string? inputPath)
    {
        var dialog = (IFileDialog)(inputPath is null ? new OpenDialog() : (object)new SaveDialog());
        try
        {
            dialog.GetOptions(out var options);
            options |= Options.ForceFileSystem | Options.PathMustExist | Options.NoChangeDir;
            options &= ~Options.AllowMultiSelect;
            if (inputPath is null)
            {
                options |= Options.FileMustExist;
            }
            else
            {
                options |= Options.OverwritePrompt | Options.StrictFileTypes | Options.NoTestFileCreate;
            }
            dialog.SetOptions(options);
            dialog.SetFileTypes(1, [new("PDF ファイル", "*.pdf")]);
            dialog.SetFileTypeIndex(1);
            if (inputPath is not null)
            {
                dialog.SetDefaultExtension("pdf");
                dialog.SetFileName(Path.GetFileNameWithoutExtension(inputPath) + "_stamped.pdf");
                SetFolder(dialog, Path.GetDirectoryName(inputPath)!);
            }

            var result = dialog.Show(owner);
            if (result == Cancelled)
                return null;
            Marshal.ThrowExceptionForHR(result);
            dialog.GetResult(out var item);
            try
            {
                item.GetDisplayName(FileSystemPath, out var name);
                try
                {
                    return Marshal.PtrToStringUni(name);
                }
                finally
                {
                    Marshal.FreeCoTaskMem(name);
                }
            }
            finally
            {
                Marshal.ReleaseComObject(item);
            }
        }
        finally
        {
            Marshal.ReleaseComObject(dialog);
        }
    }

    private static void SetFolder(IFileDialog dialog, string directory)
    {
        Marshal.ThrowExceptionForHR(SHCreateItemFromParsingName(directory, 0, in ShellItemId, out var folder));
        try
        {
            dialog.SetFolder(folder);
        }
        finally
        {
            Marshal.ReleaseComObject(folder);
        }
    }

    [Flags]
    private enum Options : uint
    {
        OverwritePrompt = 0x2,
        StrictFileTypes = 0x4,
        NoChangeDir = 0x8,
        ForceFileSystem = 0x40,
        AllowMultiSelect = 0x200,
        PathMustExist = 0x800,
        FileMustExist = 0x1000,
        NoTestFileCreate = 0x10000,
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private readonly struct FileType(string name, string pattern)
    {
        [MarshalAs(UnmanagedType.LPWStr)] public readonly string Name = name;
        [MarshalAs(UnmanagedType.LPWStr)] public readonly string Pattern = pattern;
    }

    [DllImport("shell32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    private static extern int SHCreateItemFromParsingName(
        string path, nint bindingContext, in Guid interfaceId, out IShellItem item);

    [LibraryImport("kernel32.dll", EntryPoint = "GetFileAttributesW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial uint GetFileAttributes(string path);

    [ComImport]
    [Guid("DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7")]
    private class OpenDialog { }

    [ComImport]
    [Guid("C0B4E2F3-BA21-4773-8DBA-335EC946EB8B")]
    private class SaveDialog { }

    // Slots follow IModalWindow and IFileDialog in shobjidl_core.h.
    [ComImport]
    [Guid("42F85136-DB7E-439C-85F1-E4075D135FC8")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileDialog
    {
        [PreserveSig] int Show(nint owner);
        void SetFileTypes(uint count, [MarshalAs(UnmanagedType.LPArray, SizeParamIndex = 0)] FileType[] types);
        void SetFileTypeIndex(uint index);
        void GetFileTypeIndex(out uint index);
        void Advise(nint events, out uint cookie);
        void Unadvise(uint cookie);
        void SetOptions(Options options);
        void GetOptions(out Options options);
        void SetDefaultFolder(IShellItem item);
        void SetFolder(IShellItem item);
        void GetFolder(out IShellItem item);
        void GetCurrentSelection(out IShellItem item);
        void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetFileName(out nint name);
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void GetResult(out IShellItem item);
        void AddPlace(IShellItem item, uint alignment);
        void SetDefaultExtension([MarshalAs(UnmanagedType.LPWStr)] string extension);
    }

    [ComImport]
    [Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem
    {
        void BindToHandler(nint bindingContext, in Guid handler, in Guid interfaceId, out nint item);
        void GetParent(out IShellItem parent);
        void GetDisplayName(uint format, out nint name);
    }
}
