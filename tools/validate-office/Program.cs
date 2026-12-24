// Checks translated Office files against Microsoft's own Open XML SDK. For each pair of
// folders (before, after) it reports files that have a schema problem the original did not have.
using DocumentFormat.OpenXml;
using DocumentFormat.OpenXml.Packaging;
using DocumentFormat.OpenXml.Validation;

static Dictionary<string, int>? Problems(string path)
{
    try
    {
        using OpenXmlPackage doc = Path.GetExtension(path).ToLowerInvariant() switch
        {
            ".docx" or ".docm" => WordprocessingDocument.Open(path, false),
            ".xlsx" or ".xlsm" => SpreadsheetDocument.Open(path, false),
            _ => PresentationDocument.Open(path, false),
        };
        var v = new OpenXmlValidator(FileFormatVersions.Microsoft365) { MaxNumberOfErrors = 0 };
        return v.Validate(doc).GroupBy(e => $"{e.Part?.Uri} {e.Id} {e.Description}").ToDictionary(g => g.Key, g => g.Count());
    }
    catch (Exception e)
    {
        return new() { ["cannot open: " + e.GetType().Name] = 1 };
    }
}

var before = args[0];
var after = args[1];
int files = 0, worse = 0;
var gate = new object();
void Check(string f)
{
    var a = Problems(Path.Combine(before, Path.GetFileName(f)))!;
    var b = Problems(f)!;
    var added = b.Where(p => p.Value > a.GetValueOrDefault(p.Key)).ToList();
    lock (gate)
    {
        files++;
        if (added.Count == 0) return;
        worse++;
        Console.WriteLine($"{Path.GetFileName(f)}: {added.Count} new");
        foreach (var p in added.Take(3)) Console.WriteLine($"   {p.Value} (was {a.GetValueOrDefault(p.Key)})  {p.Key}");
    }
}
// Some test files are nested so deeply that the kit needs a very large stack.
var queue = new System.Collections.Concurrent.ConcurrentQueue<string>(Directory.GetFiles(after));
var threads = Enumerable.Range(0, 3).Select(_ => new Thread(() => { while (queue.TryDequeue(out var f)) Check(f); }, 512 << 20)).ToList();
threads.ForEach(t => t.Start());
threads.ForEach(t => t.Join());
Console.WriteLine($"{files} files checked, {worse} with new problems");
return worse == 0 ? 0 : 1;
