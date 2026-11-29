namespace Pintura;

public enum HeadlessCommand
{
  List, Slide, Element, Screenshot, Check, Url, ExportJson, ExportHtml, ExportPptx, Diff, Comments, Resolve, Picks,
  Outline
}

public enum AccountCommand { Login, Logout, WhoAmI }

public class CommandLineOptions
{
  /// <summary>Null when no root was given, leaving the presentation to be discovered below the working folder.
  /// </summary>
  public string? Root { get; private init; }
  public int Port { get; private init; } = 5180;
  /// <summary>False means the port is a default the host may step past when it is already taken.</summary>
  public bool PortSpecified { get; private init; }
  /// <summary>Leaves opening the page to the caller, as a tool linking to the presentation does.</summary>
  public bool NoOpen { get; private init; }
  public HeadlessCommand? Command { get; private init; }
  public string? Slide { get; private init; }
  public string? Element { get; private init; }
  /// <summary>Where <c>--screenshot</c> writes, or null for the temporary folder, and the file <c>--export-html</c>
  /// or <c>--export</c> writes.</summary>
  public string? Output { get; private init; }
  public bool Json { get; private init; }
  /// <summary>Makes <c>--comments</c> or <c>--picks</c> list the resolved ones instead of the open ones.</summary>
  public bool Resolved { get; private init; }
  /// <summary>Makes <c>--comments</c> include done and skipped threads, not only open ones.</summary>
  public bool All { get; private init; }
  /// <summary>Limits <c>--comments --resolved</c> to the last N entries.</summary>
  public int? Last { get; private init; }
  /// <summary>The comments <c>--resolve</c> resolves.</summary>
  public List<string>? Ids { get; private init; }
  /// <summary>What <c>--diff</c> compares: a revision against the working tree, or <c>a..b</c> for two revisions.
  /// Alone it lists the changes; with <c>--check</c> or <c>--screenshot</c> it narrows or pairs what they show.
  /// </summary>
  public string? Revision { get; private init; }
  /// <summary>Adds the export's gaps to <c>--check</c>.</summary>
  public bool Export { get; private init; }
  public bool Help { get; private init; }
  /// <summary>Empty for the index, otherwise a topic name.</summary>
  public string? Documentation { get; private init; }
  /// <summary>Optional section within the topic for <c>--docs</c>.</summary>
  public string? DocumentationSection { get; private init; }
  /// <summary>The model's JSON <c>--import</c> reads, and the folder it writes.</summary>
  public string? Import { get; private init; }
  public string? ImportFolder { get; private init; }
  /// <summary>Makes <c>--import</c> write only the theme.</summary>
  public bool ThemeOnly { get; private init; }
  /// <summary>The slides <c>--export</c> or <c>--import</c> takes, or null for all of them.</summary>
  public SlideSelection? Slides { get; private init; }
  public AccountCommand? Account { get; private init; }
  /// <summary>The folder <c>--new</c> writes a presentation into.</summary>
  public string? New { get; private init; }
  public bool Version { get; private init; }

  public static CommandLineOptions Parse(string[] arguments)
  {
    string? root = null;
    int first = 0;
    if (arguments.Length > 0 && !arguments[0].StartsWith('-'))
    {
      root = arguments[0];
      first = 1;
    }

    int port = 5180;
    bool portSpecified = false;
    bool noOpen = false;
    HeadlessCommand? command = null;
    string? slide = null;
    string? element = null;
    string? output = null;
    bool outputFlag = false;
    string? revision = null;
    bool json = false;
    bool resolved = false;
    bool all = false;
    int? last = null;
    List<string>? ids = null;
    bool export = false;
    string? documentation = null;
    string? documentationSection = null;
    string? import = null;
    string? importFolder = null;
    bool themeOnly = false;
    SlideSelection? slides = null;
    for (int index = first; index < arguments.Length; index++)
    {
      string argument = arguments[index];
      switch (argument)
      {
        case "--port":
          Require(arguments, index, 1);
          portSpecified = true;
          if (!int.TryParse(arguments[++index], out port) || port is < 1 or > 65535)
          {
            throw new ArgumentException("--port requires a number from 1 through 65535.");
          }
          break;
        case "--no-open":
          noOpen = true;
          break;
        case "--list":
          RequireNoCommand(command, argument);
          command = HeadlessCommand.List;
          break;
        case "--outline":
          RequireNoCommand(command, argument);
          command = HeadlessCommand.Outline;
          break;
        case "--slide":
          RequireNoCommand(command, argument);
          Require(arguments, index, 1);
          command = HeadlessCommand.Slide;
          slide = arguments[++index];
          break;
        case "--element":
          RequireNoCommand(command, argument);
          Require(arguments, index, 2);
          command = HeadlessCommand.Element;
          slide = arguments[++index];
          element = arguments[++index];
          break;
        case "--screenshot":
          RequireNoCommand(command, argument);
          Require(arguments, index, 1);
          command = HeadlessCommand.Screenshot;
          slide = arguments[++index];
          break;
        case "--output":
          Require(arguments, index, 1);
          output = arguments[++index];
          outputFlag = true;
          break;
        case "--check":
          RequireNoCommand(command, argument);
          command = HeadlessCommand.Check;
          break;
        case "--comments":
          RequireNoCommand(command, argument);
          command = HeadlessCommand.Comments;
          break;
        case "--picks":
          RequireNoCommand(command, argument);
          command = HeadlessCommand.Picks;
          break;
        case "--resolved":
          resolved = true;
          break;
        case "--all":
          all = true;
          break;
        case "--last":
          Require(arguments, index, 1);
          if (!int.TryParse(arguments[++index], out int count) || count < 1)
          {
            throw new ArgumentException("--last requires a positive number.");
          }
          last = count;
          break;
        case "--resolve":
          RequireNoCommand(command, argument);
          Require(arguments, index, 1);
          command = HeadlessCommand.Resolve;
          ids = [.. arguments[++index].Split(',',
            StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)];
          break;
        case "--url":
          RequireNoCommand(command, argument);
          command = HeadlessCommand.Url;
          break;
        case "--export-json":
          RequireNoCommand(command, argument);
          command = HeadlessCommand.ExportJson;
          break;
        case "--export-html":
          RequireNoCommand(command, argument);
          Require(arguments, index, 1);
          command = HeadlessCommand.ExportHtml;
          output = arguments[++index];
          break;
        case "--diff":
          if (revision is not null)
          {
            throw new ArgumentException("Use --diff only once.");
          }
          revision = index + 1 < arguments.Length && !arguments[index + 1].StartsWith('-')
            ? arguments[++index]
            : "HEAD";
          break;
        case "--json":
          json = true;
          break;
        case "--export":
          // A file makes it the command; alone it adds the export's gaps to --check.
          if (index + 1 < arguments.Length && !arguments[index + 1].StartsWith('-'))
          {
            RequireNoCommand(command, argument);
            command = HeadlessCommand.ExportPptx;
            output = arguments[++index];
          }
          else
          {
            export = true;
          }
          break;
        case "--docs":
          if (documentation is not null)
          {
            throw new ArgumentException("Use --docs only once.");
          }
          documentation = "";
          if (index + 1 < arguments.Length && !arguments[index + 1].StartsWith('-'))
          {
            documentation = arguments[++index];
            if (!Pintura.Documentation.Topics.Contains(documentation))
            {
              throw new ArgumentException($"Unknown documentation topic '{documentation}'. Available: " +
                $"{string.Join(", ", Pintura.Documentation.Topics)}.");
            }
            if (index + 1 < arguments.Length && !arguments[index + 1].StartsWith('-'))
            {
              documentationSection = arguments[++index];
            }
          }
          break;
        case "--import":
          Require(arguments, index, 2);
          import = arguments[++index];
          importFolder = arguments[++index];
          break;
        case "--theme":
          themeOnly = true;
          break;
        case "--slides":
          Require(arguments, index, 1);
          slides = SlideSelection.Parse(arguments[++index]);
          break;
        case "--login":
        case "--logout":
        case "--whoami":
          if (arguments.Length != 1)
          {
            throw new ArgumentException($"{argument} cannot be combined with a presentation or another option.");
          }
          return new CommandLineOptions
          {
            Account = argument switch
            {
              "--login" => AccountCommand.Login,
              "--logout" => AccountCommand.Logout,
              _ => AccountCommand.WhoAmI
            }
          };
        case "--new":
          if (arguments.Length != 2 || index != 0)
          {
            throw new ArgumentException("--new takes the folder to create and nothing else.");
          }
          return new CommandLineOptions { New = arguments[1] };
        case "--version":
          if (arguments.Length != 1)
          {
            throw new ArgumentException("--version cannot be combined with a presentation or another option.");
          }
          return new CommandLineOptions { Version = true };
        case "--help":
        case "-h":
          return new CommandLineOptions { Help = true };
        default:
          throw new ArgumentException($"Unknown option '{argument}'.");
      }
    }

    if (revision is not null)
    {
      if (command is null)
      {
        command = HeadlessCommand.Diff;
      }
      else if (DiffCommand.IsDeck(revision))
      {
        throw new ArgumentException("--diff against a .pptx combines with nothing but --json.");
      }
      else if (command is not (HeadlessCommand.Check or HeadlessCommand.Screenshot))
      {
        throw new ArgumentException("--diff combines only with --check and --screenshot.");
      }
    }
    if (command is not null && portSpecified)
    {
      throw new ArgumentException("--port cannot be combined with --list, --outline, --slide, --element, " +
        "--screenshot, --check, --comments, --picks, --url, --export, --export-json, --export-html or --diff.");
    }
    if (noOpen && (command is not null || documentation is not null || import is not null))
    {
      throw new ArgumentException("--no-open leaves the server's page to the caller, so it cannot be combined with a " +
        "command that starts no server.");
    }
    if (resolved && command is not (HeadlessCommand.Comments or HeadlessCommand.Picks))
    {
      throw new ArgumentException("--resolved requires --comments or --picks.");
    }
    if (all && (command is not HeadlessCommand.Comments || resolved))
    {
      throw new ArgumentException("--all requires --comments without --resolved.");
    }
    if (last is not null && (command is not HeadlessCommand.Comments || !resolved))
    {
      throw new ArgumentException("--last requires --comments --resolved.");
    }
    if ((command is null or HeadlessCommand.Screenshot or HeadlessCommand.Url or HeadlessCommand.ExportJson or
      HeadlessCommand.ExportHtml or HeadlessCommand.ExportPptx or HeadlessCommand.Resolve) && json)
    {
      throw new ArgumentException("--json requires --list, --outline, --slide, --element, --check, --comments, " +
        "--picks or --diff.");
    }
    if (command is not HeadlessCommand.Check && export)
    {
      throw new ArgumentException("--export requires --check.");
    }
    if (outputFlag && command is not HeadlessCommand.Screenshot)
    {
      throw new ArgumentException("--output requires --screenshot.");
    }
    if (documentation is not null && (root is not null || command is not null || portSpecified || json ||
      export || output is not null))
    {
      throw new ArgumentException("--docs cannot be combined with a presentation or another option.");
    }
    if (import is not null && (root is not null || command is not null || revision is not null || portSpecified ||
      json || export || output is not null || documentation is not null))
    {
      throw new ArgumentException("--import cannot be combined with a presentation or another option but --theme " +
        "or --slides.");
    }
    if (themeOnly && import is null)
    {
      throw new ArgumentException("--theme requires --import.");
    }
    if (slides is not null && (themeOnly || import is null &&
      command is not (HeadlessCommand.ExportPptx or HeadlessCommand.Diff or HeadlessCommand.Check or
        HeadlessCommand.Comments or HeadlessCommand.Outline)))
    {
      throw new ArgumentException("--slides requires --check, --comments, --outline, --diff, " +
        "--export <deck.pptx>, or --import without --theme.");
    }
    return new CommandLineOptions
    {
      Root = root,
      Port = port,
      PortSpecified = portSpecified,
      NoOpen = noOpen,
      Command = command,
      Slide = slide,
      Element = element,
      Output = output,
      Revision = revision,
      Json = json,
      Resolved = resolved,
      All = all,
      Last = last,
      Ids = ids,
      Export = export,
      Documentation = documentation,
      DocumentationSection = documentationSection,
      Import = import,
      ImportFolder = importFolder,
      ThemeOnly = themeOnly,
      Slides = slides
    };
  }

  public static void PrintUsage(TextWriter writer)
  {
    writer.WriteLine("usage: pintura [<presentation>] [<command>] [options]");
    writer.WriteLine();
    writer.WriteLine("  [<presentation>] [--port <n>] [--no-open]   live preview (port 5180+)");
    writer.WriteLine("  --list [--json]   slides, layouts, and titles");
    writer.WriteLine("  --outline [--slides <list>] [--json]   deck text, charts, and tables");
    writer.WriteLine("  --slide <slide> [--json]   slide elements and frames");
    writer.WriteLine("  --element <slide> <id> [--json]   effective properties and origins");
    writer.WriteLine("  --screenshot <slide>|all|theme [--diff [<rev>]] [--output <png>]   render PNG");
    writer.WriteLine("  --check [--export] [--diff [<rev>|<a>..<b>]] [--slides <list>] [--json]   check deck");
    writer.WriteLine("  --comments [--all|--resolved [--last <n>]] [--slides <list>] [--json]   reviewer comments");
    writer.WriteLine("  --resolve <id>[,<id>...]   archive comments");
    writer.WriteLine("  --picks [--resolved] [--json]   variant picks");
    writer.WriteLine("  --url   running server URL");
    writer.WriteLine("  --export <deck.pptx> [--slides <list>]   export .pptx*");
    writer.WriteLine("  --export-json   resolved model JSON");
    writer.WriteLine("  --export-html <file>   standalone HTML");
    writer.WriteLine("  --diff [<rev>|<a>..<b>|<deck.pptx>] [--slides <list>] [--json]   diff git rev or .pptx*");
    writer.WriteLine();
    writer.WriteLine("standalone:");
    writer.WriteLine("  --new <folder>   new presentation (default theme)");
    writer.WriteLine("  --import <deck.pptx>|<deck.json> <folder> [--theme|--slides <list>]   import .pptx* or JSON");
    writer.WriteLine("  --docs [<topic> [<section>]]   format reference");
    writer.WriteLine("  --login | --logout | --whoami   editide API key (or EDITIDE_API_KEY)");
    writer.WriteLine("  --install-browser | --version | --help   fetch Chromium, version, help");
    writer.WriteLine();
    writer.WriteLine("<presentation> defaults to the single presentation within 3 folders below cwd.");
    writer.WriteLine("--slides takes ids, numbers, ranges (e.g. cover,3-5). *Needs editide API key.");
  }

  private static void Require(string[] arguments, int optionIndex, int valueCount)
  {
    if (optionIndex + valueCount >= arguments.Length ||
      arguments.Skip(optionIndex + 1).Take(valueCount).Any(argument => argument.StartsWith('-')))
    {
      throw new ArgumentException($"{arguments[optionIndex]} requires {valueCount} value(s).");
    }
  }

  private static void RequireNoCommand(HeadlessCommand? command, string argument)
  {
    if (command is not null)
    {
      throw new ArgumentException(
        "Use only one of --list, --outline, --slide, --element, --screenshot, --check, --comments, --picks, " +
        $"--resolve, --url, --export, --export-json or --export-html; found '{argument}' after another.");
    }
  }


}

/// <summary>The one presentation at or below the working folder. Descent stops at a presentation, and the depth cap
/// keeps a run from the wrong folder off the rest of the disk.</summary>
public static class PresentationDiscovery
{
  private const int MaximumDepth = 3;

  public static List<string> Find(string start)
  {
    var roots = new List<string>();
    Descend(new DirectoryInfo(start), 0, roots);
    roots.Sort(StringComparer.Ordinal);
    return roots;
  }

  private static void Descend(DirectoryInfo folder, int depth, List<string> roots)
  {
    if (File.Exists(Path.Combine(folder.FullName, "presentation.yaml")))
    {
      roots.Add(folder.FullName);
      return;
    }
    if (depth == MaximumDepth)
    {
      return;
    }
    DirectoryInfo[] children;
    try
    {
      children = folder.GetDirectories();
    }
    catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
    {
      return;
    }
    foreach (DirectoryInfo child in children.Where(Searchable))
    {
      Descend(child, depth + 1, roots);
    }
  }

  private static bool Searchable(DirectoryInfo folder)
  {
    return !folder.Name.StartsWith('.') &&
      folder.Name is not ("bin" or "obj" or "node_modules") &&
      (folder.Attributes & FileAttributes.ReparsePoint) == 0;
  }


}