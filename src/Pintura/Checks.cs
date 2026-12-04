using System.Globalization;

namespace Pintura;

/// <summary>What a check found and where: <c>revenue/takeaway</c> for an element, the slide alone, a font, or the
/// presentation. A structure error also names the file, the line, and the docs topic with the fix.</summary>
public record Finding(string Level, string Kind, string Where, string Message)
{
  public string? Slide { get; init; }
  public string? File { get; init; }
  public int? Line { get; init; }
  public string? Topic { get; init; }

  public override string ToString()
  {
    return File is null ? Message : $"{Message} in {File}:{Line}; see pintura --docs {Topic}";
  }
}

/// <summary>How the machine finds fonts, which decides the fix a missing one names.</summary>
public record FontSetting(bool Wsl, bool WindowsFontsVisible)
{
  private static readonly Lazy<FontSetting> Cached = new Lazy<FontSetting>(() => Current(FontFolders.Files()));

  public static FontSetting Default => Cached.Value;

  public static FontSetting Current(IEnumerable<string> fontFiles)
  {
    bool wsl = Environment.GetEnvironmentVariable("WSL_DISTRO_NAME") is not null;
    return new FontSetting(wsl, FontFolders.WindowsFontsVisible(fontFiles));
  }
}

public static class Checks
{
  // Layout rounds to fractions of a point, so less than this past the frame is noise rather than text.
  private const double OverflowTolerance = 0.5;
  // Edges this close meet, since the mouse rounds to whole points.
  private const double Meets = 0.5;
  /// <summary>Transparent margin, as a fraction of the image's side, beyond which a picture's frame visibly misses
  /// what it draws.</summary>
  private const double BuiltInMargin = 0.05;
  private const double NearMiss = 3;
  // Gaps in a row, and its middle against its box's centre line, this far apart are uneven rather than rounding.
  private const double Uneven = 2;
  // Adjacent backdrop containers, such as swimlane bands, sit within this gutter of one another.
  private const double LaneGap = 24;
  // Room an axis label keeps from text and from the other axis's labels, short of which it reads as squeezed.
  private const double AxisClearance = 3;
  // Professional decks set white on bright accents, as PowerPoint's own palette does, well below WCAG's 3:1; text
  // fainter than this, such as white on gold, is hard for anyone to read.
  private const double MinimumContrast = 1.8;
  // Below this many other slides agreeing, there is no rest of the presentation for one slide to differ from.
  private const int Agreeing = 2;
  private const int RepeatedOn = 3;

  /// <summary>What a change introduced and what it cleared. A finding is the same one when the other side has it word
  /// for word, or failing that the same kind at the same level on the same element, so text overflowing by more than
  /// it did is still the overflow that was there.</summary>
  public static (List<Finding> Introduced, List<Finding> Gone) Since(List<Finding> before, List<Finding> after)
  {
    var unmatched = new List<Finding>(before);
    var remaining = new List<Finding>();
    foreach (Finding finding in after)
    {
      if (!unmatched.Remove(finding))
      {
        remaining.Add(finding);
      }
    }
    var introduced = new List<Finding>();
    foreach (Finding finding in remaining)
    {
      Finding? same = unmatched.FirstOrDefault(candidate => candidate.Level == finding.Level &&
        candidate.Kind == finding.Kind && candidate.Where == finding.Where);
      if (same is null)
      {
        introduced.Add(finding);
      }
      else
      {
        unmatched.Remove(same);
      }
    }
    return (introduced, unmatched);
  }

  private sealed class Scenes(Presentation presentation)
  {
    private readonly Dictionary<string, SlideScene> built = new Dictionary<string, SlideScene>(StringComparer.Ordinal);

    public SlideScene Of(Slide slide)
    {
      if (!built.TryGetValue(slide.Id, out SlideScene? scene))
      {
        scene = SceneBuilder.Build(presentation, slide);
        built[slide.Id] = scene;
      }
      return scene;
    }


  }

  public static List<Finding> All(Presentation presentation, Measurement measurement, FontSetting fonts, bool export)
  {
    var scenes = new Scenes(presentation);
    List<Finding> findings = Structure(presentation, scenes);
    findings.AddRange(Text(measurement, fonts, presentation.Theme.Checks.Shrink));
    findings.AddRange(Contrast(measurement));
    findings.AddRange(Geometry(presentation, measurement, scenes));
    findings.AddRange(Consistency(presentation, scenes));
    findings.AddRange(Comments(presentation, scenes));
    findings.AddRange(Picks(presentation));
    if (export)
    {
      findings.AddRange(Export(presentation, measurement, scenes));
    }
    return findings;
  }

  #region Structure

  public static List<Finding> Structure(Presentation presentation)
  {
    return Structure(presentation, new Scenes(presentation));
  }

  private static List<Finding> Structure(Presentation presentation, Scenes scenes)
  {
    return presentation.Offered
      .Where(slide => slide.Error is not null)
      .Select(slide => Structure(slide.Error!, slide.Id) with { Slide = slide.Id })
      .Concat(presentation.Offered.Where(slide => slide.Error is null)
        .SelectMany(slide => Flattened(presentation, slide, scenes)))
      .Concat(Unreferenced(presentation))
      .ToList();
  }

  /// <summary>Files in <c>slides/</c>, <c>charts/</c>, or <c>tables/</c> that nothing in the presentation uses, such
  /// as leftovers after cutting a slide from <c>presentation.yaml</c>.</summary>
  private static IEnumerable<Finding> Unreferenced(Presentation presentation)
  {
    if (string.IsNullOrEmpty(presentation.Root))
    {
      yield break;
    }
    IEnumerable<string> Ordered(string folder, string pattern) => presentation.Files
      .Files(Path.Combine(presentation.Root, folder), pattern)
      .OrderBy(path => Path.GetFileName(path), StringComparer.Ordinal);

    HashSet<string> usedSlides = new HashSet<string>(
      presentation.Offered.Select(slide => slide.Id).Concat(presentation.Picks.SelectMany(PickFile.Slides)),
      StringComparer.Ordinal);
    foreach (string path in Ordered("slides", "*.yaml"))
    {
      string name = Path.GetFileName(path);
      string stem = Path.GetFileNameWithoutExtension(name);
      if (!usedSlides.Contains(stem))
      {
        yield return new Finding("warning", "structure", $"slides/{name}",
          $"not in presentation.yaml or picks.yaml; delete it or add {stem} to slides") { Topic = "presentations" };
      }
    }

    // A slide that failed to load can't name the charts and tables it uses, so wait until every slide loads.
    if (presentation.Offered.Any(slide => slide.Error is not null))
    {
      yield break;
    }

    foreach (string path in Ordered("charts", "*.yaml"))
    {
      string name = Path.GetFileName(path);
      if (!presentation.Charts.ContainsKey(Path.GetFileNameWithoutExtension(name)))
      {
        yield return new Finding("warning", "structure", $"charts/{name}",
          "no slide, layout, or theme uses this chart; delete it") { Topic = "charts" };
      }
    }

    foreach (string path in Ordered("tables", "*.yaml"))
    {
      string name = Path.GetFileName(path);
      if (!presentation.Tables.ContainsKey(Path.GetFileNameWithoutExtension(name)))
      {
        yield return new Finding("warning", "structure", $"tables/{name}",
          "no slide, layout, or theme uses this table; delete it") { Topic = "tables" };
      }
    }

    var pathComparer = OperatingSystem.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
    var usedCsvs = new HashSet<string>(pathComparer);
    foreach (Chart chart in presentation.Charts.Values)
    {
      if (!string.IsNullOrEmpty(chart.Data))
      {
        usedCsvs.Add(Path.GetFullPath(Path.Combine(presentation.Root, "charts", chart.Data)));
      }
    }
    foreach (Table table in presentation.Tables.Values)
    {
      if (!string.IsNullOrEmpty(table.Data))
      {
        usedCsvs.Add(Path.GetFullPath(Path.Combine(presentation.Root, "tables", table.Data)));
      }
    }

    foreach (string folder in new[] { "charts", "tables" })
    {
      foreach (string path in Ordered(folder, "*.csv"))
      {
        if (!usedCsvs.Contains(Path.GetFullPath(path)))
        {
          string name = Path.GetFileName(path);
          yield return new Finding("warning", "structure", $"{folder}/{name}",
            "no chart or table reads this CSV; delete it") { Topic = folder };
        }
      }
    }
  }

  /// <summary>A fill on an SVG of several colors, such as a logo, which it paints in one.</summary>
  private static IEnumerable<Finding> Flattened(Presentation presentation, Slide slide, Scenes scenes)
  {
    foreach (SceneItem item in scenes.Of(slide).Items.Where(item => item.Owner == "slide" &&
      item.Kind == "picture" && item.Properties.GetValueOrDefault("fill")?.Value is Color { IsNone: false }))
    {
      int paints = SvgPaint.Paints(presentation.Files.ReadAllText(item.Element!.PicturePath!));
      if (paints > 1)
      {
        yield return new Finding("warning", "structure", $"{slide.Id}/{item.Id}",
          $"fill paints an SVG picture of {paints} colors in one") { Slide = slide.Id };
      }
    }
  }

  /// <summary>A load error, on a slide or, when the theme or <c>presentation.yaml</c> failed, the presentation.
  /// </summary>
  public static Finding Structure(LoadException error, string where = "presentation")
  {
    return new Finding("error", "structure", where, error.Problem)
    {
      File = error.Origin.File,
      Line = error.Origin.Line,
      Topic = error.Topic
    };
  }

  #endregion

  #region Comments

  /// <summary>A comment on a slide or element that no longer exists, which renaming or deleting it by hand leaves,
  /// and a comments file git doesn't track.</summary>
  public static List<Finding> Comments(Presentation presentation)
  {
    return Comments(presentation, new Scenes(presentation));
  }

  private static List<Finding> Comments(Presentation presentation, Scenes scenes)
  {
    List<Finding> findings = Untracked(presentation, "comments",
    [
      (CommentFile.Name, "a thread resolved from it leaves no history"),
      (CommentFile.ResolvedName, "the resolved threads in it have no history")
    ]);
    foreach (Comment comment in presentation.Comments)
    {
      Slide? slide = presentation.Find(comment.Slide);
      string? problem = null;
      string where = comment.Slide;
      if (slide is null)
      {
        problem = $"comment {comment.Id} is on slide {comment.Slide}, which no longer exists; move it to a slide or " +
          "resolve it";
      }
      else if (comment.Element is string element && slide.Error is null &&
        scenes.Of(slide).Items.All(item => item.Id != element))
      {
        where = $"{comment.Slide}/{element}";
        problem = $"comment {comment.Id} is on element {element}, which no longer exists; move it to an element or " +
          "resolve it";
      }
      if (problem is not null)
      {
        findings.Add(new Finding("warning", "comments", where, problem)
        {
          Slide = slide?.Id,
          File = comment.Origin.File,
          Line = comment.Origin.Line,
          Topic = "comments"
        });
      }
    }
    return findings;
  }

  /// <summary>A comments or picks file inside a repository that git doesn't track: what is resolved out of it, or
  /// kept in the resolved file, leaves no history for anyone to learn from.</summary>
  private static List<Finding> Untracked(Presentation presentation, string kind,
    (string Name, string Problem)[] files)
  {
    var findings = new List<Finding>();
    if (presentation.Files is GitTree)
    {
      return findings;
    }
    List<(string Name, string Problem)> existing = [.. files.Where(file =>
      File.Exists(Path.Combine(presentation.Root, file.Name)))];
    if (existing.Count == 0)
    {
      return findings;
    }
    try
    {
      if (!Revisions.Inside(presentation.Root))
      {
        return findings;
      }
      (int exit, string output, _) = Revisions.Run(presentation.Root,
        ["ls-files", "-z", "--", .. existing.Select(file => file.Name)]);
      if (exit != 0)
      {
        return findings;
      }
      HashSet<string> tracked = [.. output.Split('\0', StringSplitOptions.RemoveEmptyEntries)];
      foreach ((string name, string problem) in existing)
      {
        if (!tracked.Contains(name))
        {
          findings.Add(new Finding("warning", kind, kind,
            $"{name} isn't in git, so {problem}; commit it with the slides") { Topic = kind });
        }
      }
    }
    catch (InvalidDataException)
    {
    }
    return findings;
  }

  #endregion

  #region Text

  public static List<Finding> Text(Measurement measurement, FontSetting fonts, double? shrinkLimit = null)
  {
    var candidates = new List<Candidate>();
    foreach (BoxMeasure box in measurement.Boxes)
    {
      if (box.Kind == "table" && box.Overflow > OverflowTolerance)
      {
        candidates.Add(BoxCandidate(box, "error", "overflow",
          $"its rows grow {{up to }}{Points(box.Overflow)}pt past the bottom of its frame", box.Overflow));
      }
      else if (box.Overflow > OverflowTolerance)
      {
        // The largest overflow names the group, so the worst slide's figure is the one reported.
        string message = box.Fit == "shrink"
          ? $"text overflows its box by {{up to }}{Points(box.Overflow)}pt even shrunk to {Percent(box.Scale ?? 1)}"
          : $"text runs past its frame by {{up to }}{Points(box.Overflow)}pt, at {box.Lines} " +
            $"{(box.Lines == 1 ? "line" : "lines")}";
        candidates.Add(BoxCandidate(box, "error", "overflow", message, box.Overflow));
      }
      else if (box.Tight > OverflowTolerance)
      {
        candidates.Add(BoxCandidate(box, "warning", "tight", "text barely fits its frame's width: set 1% wider, as " +
          $"another browser or PowerPoint may, it wraps {{up to }}{Points(box.Tight.Value)}pt past the frame",
          box.Tight.Value));
      }
      else if (shrinkLimit is double limit && box.Scale is double scale && scale * 100 < limit - 0.05)
      {
        candidates.Add(BoxCandidate(box, "warning", "shrink",
          $"text shrunk to {{as little as }}{Percent(scale)}, below the theme's {Points(limit)}%", -scale));
      }
    }
    foreach (BoxMeasure box in measurement.Boxes.Where(box => box.Runts is { Count: > 0 }))
    {
      IEnumerable<string> lines = box.Runts!.Select(runt =>
      {
        string words = runt.Text.Split([' ', '\t'], StringSplitOptions.RemoveEmptyEntries).Length == 1
          ? "one word" : "two words";
        string paragraph = runt.Paragraph == 0 ? "" : $"paragraph {runt.Paragraph + 1} of ";
        string what = runt.Row is int row
          ? $"{paragraph}the cell at row {row}, column {runt.Column}"
          : box.Paragraphs.Length == 1 ? "text" : $"paragraph {runt.Paragraph + 1}";
        return $"{what} wraps onto a last line of {words}, \"{runt.Text}\"";
      });
      candidates.Add(BoxCandidate(box, "warning", "runt", string.Join("; ", lines), box.Runts!.Count));
    }
    List<Finding> findings = Collapse(candidates);
    foreach (FontMeasure font in measurement.Fonts.Where(font => !font.Available))
    {
      string message = "isn't installed or in the theme's fonts/, so the text in it was drawn in a fallback font";
      if (fonts.Wsl && !fonts.WindowsFontsVisible)
      {
        message += "; to use the Windows fonts, add <dir>/mnt/c/Windows/Fonts</dir> inside <fontconfig> in " +
          "/etc/fonts/local.conf and run fc-cache -f";
      }
      findings.Add(new Finding("warning", "text", $"font {font.Family}", message));
    }
    return findings;
  }

  /// <summary>Text too faint against the color beneath it, by the WCAG contrast ratio of their luminances, such as
  /// white data labels on a light bar. Each element is one finding, naming its faintest text.</summary>
  public static List<Finding> Contrast(Measurement measurement)
  {
    var candidates = new List<Candidate>();
    foreach (IGrouping<(string Slide, string Id), ContrastMeasure> element in (measurement.Contrasts ?? [])
      .Select(text => (Text: text, Ratio: ColorMath.Contrast(text.Color, text.Backdrop)))
      .Where(pair => pair.Ratio < MinimumContrast - 0.005)
      .OrderBy(pair => pair.Ratio)
      .Select(pair => pair.Text)
      .GroupBy(text => (text.Slide, text.Id)))
    {
      ContrastMeasure faintest = element.First();
      double ratio = ColorMath.Contrast(faintest.Color, faintest.Backdrop);
      string what = faintest.Part == "label" ? "data label" : faintest.Part is null ? "text" : "axis label";
      List<string> texts = element.Select(text => text.Text).Distinct().ToList();
      string others = texts.Count > 1 ? $", and {texts.Count - 1} more like it" : "";
      string key = faintest.Owner == "slide" ? $"contrast/{faintest.Slide}/{faintest.Id}"
        : $"contrast/{faintest.Owner}/{faintest.Id}";
      candidates.Add(new Candidate(key, faintest.Owner, new Finding("warning", "text",
        $"{faintest.Slide}/{faintest.Id}", $"its {what} \"{Snippet(faintest.Text)}\", {faintest.Color} on " +
        $"{faintest.Backdrop}, has a contrast of {Points(ratio)}:1, below {Points(MinimumContrast)}:1{others}")
      {
        Slide = faintest.Slide
      }, -ratio));
    }
    return Collapse(candidates);
  }

  private static string Snippet(string text)
  {
    return text.Length <= 40 ? text : $"{text[..39].TrimEnd()}…";
  }

  private static Candidate BoxCandidate(BoxMeasure box, string level, string check, string message, double worst)
  {
    return new Candidate(box.Owner == "slide" ? $"{check}/{box.Slide}/{box.Id}" : $"{check}/{box.Owner}/{box.Id}",
      box.Owner, new Finding(level, "text", $"{box.Slide}/{box.Id}", message) { Slide = box.Slide }, worst);
  }

  #endregion

  #region Geometry

  public static List<Finding> Geometry(Presentation presentation, Measurement? measurement = null)
  {
    return Geometry(presentation, measurement, new Scenes(presentation));
  }

  private static List<Finding> Geometry(Presentation presentation, Measurement? measurement, Scenes scenes)
  {
    Dictionary<(string, string), BoxMeasure> measured = (measurement?.Boxes ?? [])
      .GroupBy(box => (box.Slide, box.Id))
      .ToDictionary(group => group.Key, group => group.First());
    Dictionary<(string, string), PictureMeasure> pictures = (measurement?.Pictures ?? [])
      .GroupBy(picture => (picture.Slide, picture.Id))
      .ToDictionary(group => group.Key, group => group.First());
    var candidates = new List<Candidate>();
    foreach (Slide slide in presentation.Offered.Where(slide => slide.Error is null))
    {
      SlideScene scene = scenes.Of(slide);
      List<Placed> items = Place(presentation, slide, scene, measured, pictures);
      List<Placed> areas = Areas(presentation.Theme, slide, scene);
      HashSet<Placed> backdrops = Backdrops(items);
      candidates.AddRange(WideTables(presentation, slide, scene));
      candidates.AddRange(OffSlide(presentation, slide, items));
      candidates.AddRange(Overlaps(slide, items, backdrops));
      candidates.AddRange(ChartLabels(slide, items, measurement));
      candidates.AddRange(PushedLabels(slide, items, measurement));
      candidates.AddRange(LabelsOverAxes(slide, items, measurement));
      candidates.AddRange(SqueezedAxes(slide, items, measurement));
      candidates.AddRange(Crossings(slide, items, backdrops));
      candidates.AddRange(NearMisses(slide, items, areas));
      candidates.AddRange(UnevenRows(slide, items));
      candidates.AddRange(Margins(slide, scene, items, pictures));
    }
    return Collapse(candidates);
  }

  /// <summary>Tables whose columns need more than the frame gives them: wider than it, or leaving nothing for the
  /// columns without a width.</summary>
  private static IEnumerable<Candidate> WideTables(Presentation presentation, Slide slide, SlideScene scene)
  {
    foreach (SceneItem item in scene.Items.Where(item => item.Table is not null))
    {
      Table table = presentation.Tables[item.Element!.Table!];
      double frame = item.Frame!.Rect[2];
      double given = table.Columns.Sum(column => column.Width ?? 0);
      int shared = table.ColumnCount - table.Columns.Count(column => column.Width is not null);
      string? problem = given - frame > OverflowTolerance
        ? $"its columns add up to {Points(given)}pt, {Points(given - frame)}pt wider than its {Points(frame)}pt frame"
        : shared > 0 && frame - given < OverflowTolerance
          ? $"its columns with a width fill its {Points(frame)}pt frame, leaving nothing for the {shared} without one"
          : null;
      if (problem is not null)
      {
        Candidate candidate = new Placed(item.Id, item.Id, item.Owner, [])
          .Report(slide, "wide", "geometry", problem);
        yield return candidate with { Finding = candidate.Finding with { Level = "error" } };
      }
    }
  }

  private static IEnumerable<Candidate> OffSlide(Presentation presentation, Slide slide, List<Placed> items)
  {
    (double width, double height) = (presentation.Size[0], presentation.Size[1]);
    foreach (Placed item in items)
    {
      (double left, double top, double right, double bottom) = item.Reach;
      var sides = new List<string>();
      void Past(double distance, string side)
      {
        if (distance > OverflowTolerance)
        {
          sides.Add($"{Points(distance)}pt past the slide's {side} edge");
        }
      }
      Past(-left, "left");
      Past(-top, "top");
      Past(right - width, "right");
      Past(bottom - height, "bottom");
      if (sides.Count > 0)
      {
        yield return item.Report(slide, "off", "geometry", $"runs {string.Join(" and ", sides)}");
      }
    }
  }

  /// <summary>Textless shapes drawn behind at least one drawn element they contain, such as swimlane bands or matrix
  /// frames. A card holding only bare text, such as a KPI tile, stays a foreground card.</summary>
  private static HashSet<Placed> Backdrops(List<Placed> items)
  {
    var backdrops = new HashSet<Placed>(ReferenceEqualityComparer.Instance);
    for (int index = 0; index < items.Count; index++)
    {
      Placed item = items[index];
      if (item.Kind != "shape" || item.HasText || item.Rotated)
      {
        continue;
      }
      if (items.Skip(index + 1).Any(front => !front.IsLine && !front.Rotated && front.Sides is null &&
        item.Contains(front) && !front.Contains(item)))
      {
        backdrops.Add(item);
      }
    }
    return backdrops;
  }

  /// <summary>Partial overlaps only: a box inside another, such as a label on a card, is layering by design, a
  /// foreground item straddling adjacent backdrop containers sits across them by design, and lines meet what they
  /// connect.</summary>
  private static IEnumerable<Candidate> Overlaps(Slide slide, List<Placed> items, HashSet<Placed> backdrops)
  {
    List<Placed> boxes = items.Where(item => !item.IsLine && !item.Rotated).ToList();
    for (int later = 1; later < boxes.Count; later++)
    {
      Placed top = boxes[later];
      List<Placed> straddled = backdrops.Contains(top)
        ? []
        : boxes.Take(later)
          .Where(under => backdrops.Contains(under) && BoxesOverlap(top, under))
          .ToList();
      bool straddlesBackdrops = straddled.Count >= 2 &&
        AdjacentBackdrops(straddled) &&
        top.Left >= straddled.Min(under => under.Left) - Meets &&
        top.Top >= straddled.Min(under => under.Top) - Meets &&
        top.Right <= straddled.Max(under => under.Right) + Meets &&
        top.Bottom <= straddled.Max(under => under.Bottom) + Meets;
      for (int earlier = 0; earlier < later; earlier++)
      {
        Placed under = boxes[earlier];
        if (!BoxesOverlap(top, under))
        {
          continue;
        }
        if (straddlesBackdrops && backdrops.Contains(under))
        {
          continue;
        }
        double width = Math.Min(top.Right, under.Right) - Math.Max(top.Left, under.Left);
        double height = Math.Min(top.Bottom, under.Bottom) - Math.Max(top.Top, under.Top);
        yield return top.Report(slide, $"overlap/{under.Id}", "geometry",
          $"overlaps {under.Name} by {Points(width)} × {Points(height)}pt", other: under);
      }
    }
  }

  private static bool AdjacentBackdrops(List<Placed> panels)
  {
    if (panels.Count < 2)
    {
      return false;
    }
    var visited = new HashSet<int> { 0 };
    var queue = new Queue<int>();
    queue.Enqueue(0);
    while (queue.Count > 0)
    {
      Placed current = panels[queue.Dequeue()];
      for (int index = 0; index < panels.Count; index++)
      {
        if (!visited.Contains(index) && ShareBoundary(current, panels[index]))
        {
          visited.Add(index);
          queue.Enqueue(index);
        }
      }
    }
    return visited.Count == panels.Count;
  }

  private static bool ShareBoundary(Placed first, Placed second)
  {
    double horizontalOverlap = Math.Min(first.Right, second.Right) - Math.Max(first.Left, second.Left);
    double verticalOverlap = Math.Min(first.Bottom, second.Bottom) - Math.Max(first.Top, second.Top);
    double horizontalGap = Math.Max(first.Left, second.Left) - Math.Min(first.Right, second.Right);
    double verticalGap = Math.Max(first.Top, second.Top) - Math.Min(first.Bottom, second.Bottom);
    return (horizontalOverlap > OverflowTolerance && verticalGap <= LaneGap) ||
      (verticalOverlap > OverflowTolerance && horizontalGap <= LaneGap);
  }

  private static bool BoxesOverlap(Placed first, Placed second)
  {
    double width = Math.Min(first.Right, second.Right) - Math.Max(first.Left, second.Left);
    double height = Math.Min(first.Bottom, second.Bottom) - Math.Max(first.Top, second.Top);
    if (width <= OverflowTolerance || height <= OverflowTolerance || first.Contains(second) || second.Contains(first))
    {
      return false;
    }
    return (first.Hulls is null && second.Hulls is null) || HullsOverlap(first, second);
  }

  /// <summary>True when any convex part of <paramref name="first"/> overlaps any convex part of
  /// <paramref name="second"/> by more than <see cref="OverflowTolerance"/> along every separating axis.</summary>
  private static bool HullsOverlap(Placed first, Placed second)
  {
    (double X, double Y)[][] firstHulls = first.Hulls ?? [BoxHull(first)];
    (double X, double Y)[][] secondHulls = second.Hulls ?? [BoxHull(second)];
    return firstHulls.Any(a => secondHulls.Any(b => PolygonsOverlap(a, b)));
  }

  private static (double X, double Y)[] BoxHull(Placed item)
  {
    return [(item.Left, item.Top), (item.Right, item.Top), (item.Right, item.Bottom), (item.Left, item.Bottom)];
  }

  private static bool PolygonsOverlap((double X, double Y)[] first, (double X, double Y)[] second)
  {
    if (first.Length < 3 || second.Length < 3)
    {
      return false;
    }
    return !Separated(first, second) && !Separated(second, first);

    static bool Separated((double X, double Y)[] axes, (double X, double Y)[] other)
    {
      for (int index = 0; index < axes.Length; index++)
      {
        (double X, double Y) start = axes[index];
        (double X, double Y) end = axes[(index + 1) % axes.Length];
        double dx = end.X - start.X;
        double dy = end.Y - start.Y;
        double length = double.Hypot(dx, dy);
        if (length == 0)
        {
          continue;
        }
        (double nx, double ny) = (-dy / length, dx / length);
        (double minA, double maxA) = Project(axes, nx, ny);
        (double minB, double maxB) = Project(other, nx, ny);
        if (Math.Min(maxA, maxB) - Math.Max(minA, minB) <= OverflowTolerance)
        {
          return true;
        }
      }
      return false;
    }

    static (double Min, double Max) Project((double X, double Y)[] polygon, double nx, double ny)
    {
      double min = double.PositiveInfinity;
      double max = double.NegativeInfinity;
      foreach ((double x, double y) in polygon)
      {
        double projection = x * nx + y * ny;
        if (projection < min)
        {
          min = projection;
        }
        if (projection > max)
        {
          max = projection;
        }
      }
      return (min, max);
    }
  }

  /// <summary>A line or arc running through something between its ends, as a connector routed through a box it
  /// doesn't join does. One ending inside a box points into it, as a callout's line points at a chart, one with both
  /// ends on or inside a box divides it, and a backdrop container sits behind connectors. Text with nothing drawn
  /// around it is crossed only where its lines of text are.</summary>
  private static IEnumerable<Candidate> Crossings(Slide slide, List<Placed> items, HashSet<Placed> backdrops)
  {
    foreach (Placed line in items.Where(item => item.Path is not null))
    {
      foreach (Placed other in items.Where(other => !other.IsLine && !other.Rotated && !backdrops.Contains(other)))
      {
        bool inked = other.Sides is not null && other.Ink is not null;
        if (other.Kind == "shape" && !other.HasText && OnOrInside(line.Path![0], other) &&
          OnOrInside(line.Path[^1], other))
        {
          continue;
        }
        double[][] rects = inked ? other.Ink! : [[other.Left, other.Top, other.Right - other.Left,
          other.Bottom - other.Top]];
        bool Inside(double[] point) => rects.Any(rect => point[0] > rect[0] + Meets &&
          point[0] < rect[0] + rect[2] - Meets && point[1] > rect[1] + Meets && point[1] < rect[1] + rect[3] - Meets);
        if (!Inside(line.Path![0]) && !Inside(line.Path[^1]) && line.Path.Any(Inside))
        {
          yield return line.Report(slide, $"through/{other.Id}", "geometry",
            $"runs through {other.Name}{(inked ? "'s text" : "")}", other: other);
        }
      }
    }
  }

  private static bool OnOrInside(double[] point, Placed box)
  {
    return point[0] >= box.Left - Meets && point[0] <= box.Right + Meets &&
      point[1] >= box.Top - Meets && point[1] <= box.Bottom + Meets;
  }

  /// <summary>Text crossing a chart's labels. Its frame inside the chart's passes <see cref="Overlaps"/> as layering,
  /// so the lines of text as drawn are what meet the labels.</summary>
  private static IEnumerable<Candidate> ChartLabels(Slide slide, List<Placed> items, Measurement? measurement)
  {
    foreach (ChartMeasure chart in (measurement?.Charts ?? []).Where(chart => chart.Slide == slide.Id))
    {
      foreach (BoxMeasure box in (measurement?.Boxes ?? []).Where(box => box.Slide == slide.Id && box.Ink is not null))
      {
        List<string> crossed = chart.Labels
          .Where(label => box.Ink!.Any(line => Crosses(line, label.Rect)))
          .Select(label => label.Text)
          .Distinct()
          .ToList();
        Placed? item = items.FirstOrDefault(item => item.Id == box.Id);
        Placed? under = items.FirstOrDefault(item => item.Id == chart.Id);
        if (crossed.Count == 0 || item is null || under is null)
        {
          continue;
        }
        string labels = crossed.Count == 1 ? $"label {crossed[0]}"
          : $"labels {string.Join(", ", crossed.SkipLast(1))} and {crossed[^1]}";
        yield return item.Report(slide, $"chart-label/{chart.Id}", "geometry",
          $"its text crosses {under.Name}'s {labels}", other: under);
      }
    }
  }

  /// <summary>Data labels the chart's edge pushed back over their own bar or point, since the axis ends too near
  /// them. PowerPoint pushes them the same way.</summary>
  private static IEnumerable<Candidate> PushedLabels(Slide slide, List<Placed> items, Measurement? measurement)
  {
    foreach (ChartMeasure chart in (measurement?.Charts ?? []).Where(chart => chart.Slide == slide.Id))
    {
      Placed? item = items.FirstOrDefault(item => item.Id == chart.Id);
      if (item is null)
      {
        continue;
      }
      foreach (IGrouping<string, ChartLabel> edge in chart.Labels.Where(label => label.Moved is not null)
        .GroupBy(label => label.Moved!))
      {
        List<string> pushed = edge.Select(label => label.Text).Distinct().ToList();
        string labels = pushed.Count == 1 ? $"data label {pushed[0]} has"
          : $"data labels {string.Join(", ", pushed.SkipLast(1))} and {pushed[^1]} have";
        string drawn = pushed.Count == 1 ? "it's drawn over its data" : "they're drawn over their data";
        string fix = edge.Key is "top" or "right" ? "raise its value axis's max" : "lower its value axis's min";
        yield return item.Report(slide, $"pushed-label/{edge.Key}", "geometry",
          $"its {labels} no room past its {edge.Key} edge, so {drawn}; {fix}");
      }
    }
  }

  /// <summary>Data labels drawn over the chart's own axis labels, as PowerPoint draws a negative bar's label at the
  /// foot of its axis over the category labels.</summary>
  private static IEnumerable<Candidate> LabelsOverAxes(Slide slide, List<Placed> items, Measurement? measurement)
  {
    string List(List<string> texts) =>
      texts.Count == 1 ? texts[0] : $"{string.Join(", ", texts.SkipLast(1))} and {texts[^1]}";
    foreach (ChartMeasure chart in (measurement?.Charts ?? []).Where(chart => chart.Slide == slide.Id))
    {
      Placed? item = items.FirstOrDefault(item => item.Id == chart.Id);
      List<ChartLabel> axes = chart.Labels
        .Where(label => label.Part is "category_axis" or "value_axis" or "secondary_axis")
        .ToList();
      List<(ChartLabel Data, ChartLabel Axis)> crossings = chart.Labels
        .Where(label => label.Part == "label")
        .SelectMany(data => axes.Where(axis => Crosses(data.Rect, axis.Rect)).Select(axis => (data, axis)))
        .ToList();
      if (item is null || crossings.Count == 0)
      {
        continue;
      }
      List<string> data = crossings.Select(crossing => crossing.Data.Text).Distinct().ToList();
      List<string> crossed = crossings.Select(crossing => crossing.Axis.Text).Distinct().ToList();
      bool categories = crossings.All(crossing => crossing.Axis.Part == "category_axis");
      string kind = categories ? "category" : "axis";
      string message = $"its data {(data.Count == 1 ? "label" : "labels")} {List(data)} " +
        $"{(data.Count == 1 ? "crosses" : "cross")} its {kind} {(crossed.Count == 1 ? "label" : "labels")} " +
        List(crossed);
      yield return item.Report(slide, "label-over-axis", "geometry",
        categories ? $"{message}; lower its value axis's min" : message);
    }
  }

  /// <summary>Axis labels short of a few points from the other axis's labels, as a date axis's first date meets the
  /// lowest value at the plot's corner, or from text beside the chart, such as its units line. Text crossing any of the
  /// chart's labels is <see cref="ChartLabels"/>'s.</summary>
  private static IEnumerable<Candidate> SqueezedAxes(Slide slide, List<Placed> items, Measurement? measurement)
  {
    foreach (ChartMeasure chart in (measurement?.Charts ?? []).Where(chart => chart.Slide == slide.Id))
    {
      if (items.FirstOrDefault(item => item.Id == chart.Id) is not { } item)
      {
        continue;
      }
      List<ChartLabel> values = chart.Labels.Where(label => label.Part is "value_axis" or "secondary_axis").ToList();
      List<ChartLabel> categories = chart.Labels.Where(label => label.Part == "category_axis").ToList();
      var squeezed = new List<string>();
      foreach (ChartLabel value in values)
      {
        foreach (ChartLabel category in categories.Where(category => Gap(value.Rect, category.Rect) < AxisClearance))
        {
          squeezed.Add(Crosses(value.Rect, category.Rect) ? $"{value.Text} crosses {category.Text}"
            : $"{value.Text} {Apart(Gap(value.Rect, category.Rect))} {category.Text}");
        }
      }
      foreach (BoxMeasure box in (measurement?.Boxes ?? []).Where(box => box.Slide == slide.Id && box.Ink is not null &&
        !box.Ink.Any(line => chart.Labels.Any(label => Crosses(line, label.Rect)))))
      {
        foreach (ChartLabel label in values.Concat(categories))
        {
          double nearest = box.Ink!.Select(line => Gap(line, label.Rect)).DefaultIfEmpty(double.MaxValue).Min();
          if (nearest < AxisClearance)
          {
            string name = items.FirstOrDefault(other => other.Id == box.Id)?.Name ?? box.Id;
            squeezed.Add($"{label.Text} {Apart(nearest)} {name}'s text");
          }
        }
      }
      if (squeezed.Count > 0)
      {
        yield return item.Report(slide, "squeezed", "geometry",
          $"its axis labels are squeezed: {string.Join("; ", squeezed.Distinct())}; leave {Points(AxisClearance)}pt " +
          "around them");
      }
    }
  }

  private static string Apart(double gap)
  {
    return gap < Meets ? "touches" : $"is {Points(gap)}pt from";
  }

  /// <summary>How far apart two rectangles are, along whichever axis separates them; negative where they overlap.
  /// </summary>
  private static double Gap(double[] first, double[] second)
  {
    return new[]
    {
      second[0] - (first[0] + first[2]), first[0] - (second[0] + second[2]),
      second[1] - (first[1] + first[3]), first[1] - (second[1] + second[3])
    }.Max();
  }

  private static bool Crosses(double[] first, double[] second)
  {
    double width = Math.Min(first[0] + first[2], second[0] + second[2]) - Math.Max(first[0], second[0]);
    double height = Math.Min(first[1] + first[3], second[1] + second[3]) - Math.Max(first[1], second[1]);
    return width > OverflowTolerance && height > OverflowTolerance;
  }

  /// <summary>An edge a few points from the same side of another item or area without meeting it: a left edge
  /// against left edges, a top against tops. Facing edges a few points apart are spacing, and items sharing a centre
  /// line, such as an icon beside its label, are aligned on it. The later item of a pair is the one reported, since
  /// it is the one placed against the other, but an edge meeting anything is aligned. Regular evenly-spaced stacks
  /// only expose their outer bounds along the stack axis, so middle items don't flag coincidences with another column.
  /// </summary>
  private static IEnumerable<Candidate> NearMisses(Slide slide, List<Placed> items, List<Placed> areas)
  {
    // Once each, since comparing every pair would otherwise search for containers again per pair.
    var containers = new Dictionary<Placed, Placed?>(ReferenceEqualityComparer.Instance);
    foreach (Placed each in items)
    {
      containers[each] = Container(each, items);
    }
    Dictionary<Placed, HashSet<string>> interior = StackInterior(items, containers);
    bool IsInterior(Placed owner, Edge edge) =>
      interior.TryGetValue(owner, out HashSet<string>? sides) && sides.Contains(edge.Side);
    for (int index = 0; index < items.Count; index++)
    {
      Placed item = items[index];
      if (item.Rotated)
      {
        continue;
      }
      Placed? container = containers[item];
      bool Comparable(Placed other) => !other.Rotated && (containers[other] == container || other == container ||
        containers[other] == item);
      List<Placed> others = items.Where((_, position) => position != index).Where(Comparable).Concat(areas).ToList();
      // Areas first, so a tie names the area, which is what an element is usually meant to meet.
      List<Placed> before = areas.Concat(items.Take(index).Where(Comparable)).ToList();
      var misses = new List<string>();
      foreach (Edge edge in item.Edges())
      {
        if (IsInterior(item, edge))
        {
          continue;
        }
        if (others.SelectMany(other => other.Edges()).Any(other => edge.Matches(other) &&
          Math.Abs(other.At - edge.At) <= Meets))
        {
          continue;
        }
        (Placed Owner, Edge Edge)? nearest = before
          .SelectMany(other => other.Edges()
            .Where(candidate => !IsInterior(other, candidate))
            .Select(candidate => (Owner: other, Edge: candidate)))
          .Where(pair => edge.Matches(pair.Edge) && Math.Abs(pair.Edge.At - edge.At) <= NearMiss &&
            !item.Centred(pair.Owner, edge.Vertical))
          .OrderBy(pair => Math.Abs(pair.Edge.At - edge.At))
          .Select(pair => ((Placed, Edge)?)pair)
          .FirstOrDefault();
        if (nearest is ({ } other, { } near))
        {
          string axis = edge.Vertical ? "x" : "y";
          misses.Add($"{edge.Name} at {axis} {Points(edge.At)} is {Points(Math.Abs(near.At - edge.At))}pt from " +
            $"{other.Name}'s {near.Name} at {axis} {Points(near.At)}");
        }
      }
      if (misses.Count > 0)
      {
        yield return item.Report(slide, "near", "geometry", string.Join("; ", misses));
      }
    }
  }

  /// <summary>Interior stack-axis sides (<c>top</c>/<c>bottom</c> for a vertical stack, <c>left</c>/<c>right</c> for a
  /// horizontal one) of items in a regular evenly-spaced stack of three or more identically sized items.</summary>
  private static Dictionary<Placed, HashSet<string>> StackInterior(List<Placed> items,
    Dictionary<Placed, Placed?> containers)
  {
    var interior = new Dictionary<Placed, HashSet<string>>(ReferenceEqualityComparer.Instance);
    List<Placed> boxes = items.Where(item => !item.IsLine && !item.Rotated).ToList();
    void Add(Placed item, string side)
    {
      if (!interior.TryGetValue(item, out HashSet<string>? sides))
      {
        sides = new HashSet<string>(StringComparer.Ordinal);
        interior[item] = sides;
      }
      sides.Add(side);
    }
    void Scan(bool vertical)
    {
      double Cross(Placed item) => vertical ? item.Left : item.Top;
      double Along(Placed item) => vertical ? item.Top : item.Left;
      string firstSide = vertical ? "top" : "left";
      string secondSide = vertical ? "bottom" : "right";
      var groups = new List<List<Placed>>();
      foreach (Placed item in boxes)
      {
        List<Placed>? group = groups.FirstOrDefault(group => group.All(other =>
          containers[other] == containers[item] &&
          Math.Abs(Cross(other) - Cross(item)) <= Meets &&
          Math.Abs(other.Width - item.Width) <= Meets &&
          Math.Abs(other.Height - item.Height) <= Meets));
        if (group is null)
        {
          groups.Add([item]);
        }
        else
        {
          group.Add(item);
        }
      }
      foreach (List<Placed> group in groups.Where(group => group.Count >= 3))
      {
        List<Placed> sorted = group.OrderBy(Along).ToList();
        int start = 0;
        while (start < sorted.Count - 2)
        {
          double minStep = Along(sorted[start + 1]) - Along(sorted[start]);
          double maxStep = minStep;
          if (minStep <= Meets)
          {
            start++;
            continue;
          }
          int end = start + 1;
          while (end < sorted.Count - 1)
          {
            double step = Along(sorted[end + 1]) - Along(sorted[end]);
            if (step <= Meets || Math.Max(maxStep, step) - Math.Min(minStep, step) > Meets)
            {
              break;
            }
            minStep = Math.Min(minStep, step);
            maxStep = Math.Max(maxStep, step);
            end++;
          }
          if (end - start >= 2)
          {
            for (int member = start; member <= end; member++)
            {
              if (member > start)
              {
                Add(sorted[member], firstSide);
              }
              if (member < end)
              {
                Add(sorted[member], secondSide);
              }
            }
            start = end;
          }
          else
          {
            start++;
          }
        }
      }
    }
    Scan(vertical: true);
    Scan(vertical: false);
    return interior;
  }

  /// <summary>Three or more items side by side inside a box, such as logos in a card, with unequal gaps between them, or
  /// their middle off the box's centre line: the middle item when there's one, the middle gap when there isn't. Text
  /// with nothing drawn around it has no edges to space, so it is no item of a row. Rows following columns outside
  /// their box, such as swimlane cards, and evenly spaced rows aligned to the box's left edge or beside its own text
  /// are placed by those grids rather than centred on the box.</summary>
  private static IEnumerable<Candidate> UnevenRows(Slide slide, List<Placed> items)
  {
    var containers = new Dictionary<Placed, Placed?>(ReferenceEqualityComparer.Instance);
    foreach (Placed item in items)
    {
      containers[item] = Container(item, items);
    }
    List<Placed> spaced = items.Where(item => !item.IsLine && !item.Rotated && item.Sides is null).ToList();
    foreach (IGrouping<Placed, Placed> inside in spaced
      .Select(item => (Item: item, Box: containers[item]))
      .Where(pair => pair.Box is { Kind: "shape" })
      .GroupBy(pair => pair.Box!, pair => pair.Item))
    {
      Placed box = inside.Key;
      List<Placed> outside = items.Where(other => !other.IsLine && !other.Rotated && other != box &&
        !box.Contains(other) && !other.Contains(box)).ToList();
      List<Placed> siblings = items.Where(other => !other.IsLine && !other.Rotated && containers[other] == box).ToList();
      foreach (List<Placed> row in Rows(inside.ToList()).Where(row => row.Count >= 3))
      {
        double[] gaps = [.. row.Zip(row.Skip(1), (left, right) => right.Left - left.Right)];
        if (gaps.Any(gap => gap < -Meets))
        {
          continue;
        }
        if (FollowsExternalColumns(row, outside))
        {
          continue;
        }
        string names = $"{string.Join(", ", row.SkipLast(1).Select(item => item.Name))} and {row[^1].Name}";
        var problems = new List<string>();
        bool equalGaps = gaps.Max() - gaps.Min() <= Uneven;
        if (!equalGaps)
        {
          problems.Add($"gaps of {string.Join(", ", gaps.SkipLast(1).Select(Points))} and {Points(gaps[^1])}pt");
        }
        double centre = (box.Left + box.Right) / 2;
        int middle = row.Count / 2;
        (string what, double at) = row.Count % 2 == 1
          ? (row[middle].Name, (row[middle].Left + row[middle].Right) / 2)
          : ($"the gap between {row[middle - 1].Name} and {row[middle].Name}",
            (row[middle - 1].Right + row[middle].Left) / 2);
        bool leftAligned = Math.Abs(row[0].Left - (box.Left + box.LeftInset)) <= Meets ||
          siblings.Any(sibling => !row.Contains(sibling) && sibling.Shows("left") &&
            Math.Abs(row[0].Left - sibling.Left) <= Meets);
        bool besideText = SharesBandWithText(row, box);
        if (Math.Abs(at - centre) > Uneven && !(equalGaps && (leftAligned || besideText)))
        {
          problems.Add($"{what} sits {Points(Math.Abs(at - centre))}pt {(at > centre ? "right" : "left")} of the " +
            "box's centre line");
        }
        if (problems.Count > 0)
        {
          yield return box.Report(slide, $"uneven/{row[0].Id}", "geometry",
            $"its row of {names} is uneven: {string.Join("; ", problems)}");
        }
      }
    }
  }

  private static bool FollowsExternalColumns(List<Placed> row, List<Placed> outside)
  {
    var owner = new Dictionary<Placed, int>(ReferenceEqualityComparer.Instance);
    int matched = 0;
    for (int index = 0; index < row.Count; index++)
    {
      var seen = new HashSet<Placed>(ReferenceEqualityComparer.Instance);
      if (Match(index, seen) && ++matched >= 2)
      {
        return true;
      }
    }
    return false;

    bool Match(int index, HashSet<Placed> seen)
    {
      Placed item = row[index];
      double itemCentre = (item.Left + item.Right) / 2;
      foreach (Placed other in outside)
      {
        if (!seen.Add(other))
        {
          continue;
        }
        bool aligns = (other.Shows("left") && Math.Abs(item.Left - other.Left) <= Meets) ||
          (other.HasHorizontalCentre && Math.Abs(itemCentre - (other.Left + other.Right) / 2) <= Meets);
        if (aligns && (!owner.TryGetValue(other, out int current) || Match(current, seen)))
        {
          owner[other] = index;
          return true;
        }
      }
      return false;
    }
  }

  private static bool SharesBandWithText(List<Placed> row, Placed box)
  {
    if (box.Ink is null)
    {
      return false;
    }
    double rowTop = row.Min(item => item.Top);
    double rowBottom = row.Max(item => item.Bottom);
    double rowMiddle = (rowTop + rowBottom) / 2;
    double rowLeft = row[0].Left;
    double rowRight = row[^1].Right;
    return box.Ink.Any(line =>
    {
      double lineTop = line[1];
      double lineBottom = line[1] + line[3];
      double lineMiddle = (lineTop + lineBottom) / 2;
      bool sameBand = (lineMiddle >= rowTop && lineMiddle <= rowBottom) ||
        (rowMiddle >= lineTop && rowMiddle <= lineBottom);
      bool extendsBeside = line[0] + line[2] > rowRight + Meets || line[0] < rowLeft - Meets;
      return sameBand && extendsBeside;
    });
  }

  /// <summary>Items grouped into rows, left to right, each sharing the height of the others in its row: every one's
  /// middle within the others' tops and bottoms.</summary>
  private static List<List<Placed>> Rows(List<Placed> items)
  {
    var rows = new List<List<Placed>>();
    foreach (Placed item in items.OrderBy(item => (item.Top + item.Bottom) / 2))
    {
      double middle = (item.Top + item.Bottom) / 2;
      List<Placed>? row = rows.FirstOrDefault(row => row.All(other => middle >= other.Top && middle <= other.Bottom &&
        (other.Top + other.Bottom) / 2 >= item.Top && (other.Top + other.Bottom) / 2 <= item.Bottom));
      if (row is null)
      {
        rows.Add([item]);
      }
      else
      {
        row.Add(item);
      }
    }
    return rows.Select(row => row.OrderBy(item => item.Left).ToList()).ToList();
  }

  /// <summary>Pictures whose image has transparent margins built in, so their frame, and anything aligned to it,
  /// misses what they draw. An icon, an SVG given a fill, keeps the padding its set draws every icon with.</summary>
  private static IEnumerable<Candidate> Margins(Slide slide, SlideScene scene, List<Placed> items,
    Dictionary<(string, string), PictureMeasure> pictures)
  {
    foreach (SceneItem item in scene.Items
      .Where(item => item.Kind == "picture" && !item.Properties.ContainsKey("fill")))
    {
      if (pictures.GetValueOrDefault((slide.Id, item.Id))?.Margins is not [double left, double top, double right,
        double bottom] || items.FirstOrDefault(placed => placed.Id == item.Id) is not { } placed)
      {
        continue;
      }
      static IEnumerable<string> Sides(string dimension, (double Margin, string Side)[] sides)
      {
        return sides.Where(side => side.Margin > BuiltInMargin)
          .Select((side, index) => $"{Math.Round(side.Margin * 100)}%{(index == 0 ? $" of its {dimension}" : "")} " +
            side.Side);
      }
      List<string> parts = [
        .. Sides("width", [(left, "on the left"), (right, "on the right")]),
        .. Sides("height", [(top, "at the top"), (bottom, "at the bottom")])
      ];
      if (parts.Count > 0)
      {
        string sides = parts.Count == 1 ? parts[0] : $"{string.Join(", ", parts.SkipLast(1))} and {parts[^1]}";
        object file = item.Properties["picture"].Value;
        yield return placed.Report(slide, $"margins/{file}", "geometry",
          $"{file} has empty margins built in, {sides}, so its frame doesn't meet what it draws; trim the file");
      }
    }
  }

  /// <summary>The smallest item an item is layered inside, such as a chart under a highlight. Its edges follow what
  /// it sits on, so it only lines up with that item and others layered on it.</summary>
  private static Placed? Container(Placed item, List<Placed> items)
  {
    return items.Where(other => other != item && !other.IsLine && !other.Rotated && other.Contains(item) &&
        !item.Contains(other))
      .MinBy(other => (other.Right - other.Left) * (other.Bottom - other.Top));
  }

  private static List<Placed> Place(Presentation presentation, Slide slide, SlideScene scene,
    Dictionary<(string, string), BoxMeasure> measured, Dictionary<(string, string), PictureMeasure> pictures)
  {
    Layout layout = presentation.Theme.Layouts[slide.Layout];
    var placed = new List<Placed>();
    foreach (SceneItem item in scene.Items
      .Where(item => item.Element?.Decorative != true))
    {
      string owner = item.Role is null
        ? item.Owner
        : presentation.Theme.PlaceholderFrame(layout, item.Role == "title" ? "title" : item.Id,
          item.Role == "title" ? slide.Title : slide.Placeholders[item.Id]).Owner;
      string name = item.Role == "title" ? "the title" : item.Id;
      if (item.From is double[] start)
      {
        double[] end = item.To!;
        int steps = Math.Max(2, (int)Math.Ceiling(double.Hypot(end[0] - start[0], end[1] - start[1])));
        placed.Add(new Placed(item.Id, name, owner, [start[0], start[1], end[0] - start[0], end[1] - start[1]])
        {
          Line = [start, end],
          Path = [.. Enumerable.Range(0, steps + 1).Select(step => new[]
          {
            start[0] + (end[0] - start[0]) * step / steps, start[1] + (end[1] - start[1]) * step / steps
          })]
        });
        continue;
      }
      if (item.Frame is not Frame frame)
      {
        continue;
      }
      if (item.Arc is double[] arc)
      {
        double[][] path = ArcPoints(frame.Rect, arc[0], arc[1]);
        (double left, double top) = (path.Min(point => point[0]), path.Min(point => point[1]));
        placed.Add(new Placed(item.Id, name, owner,
          [left, top, path.Max(point => point[0]) - left, path.Max(point => point[1]) - top])
        {
          Curve = true,
          Path = path
        });
        continue;
      }
      double[] rect = [.. pictures.GetValueOrDefault((slide.Id, item.Id))?.Drawn ?? frame.Rect];
      if (measured.GetValueOrDefault((slide.Id, item.Id)) is { Height: double grown } box)
      {
        rect[3] = grown;
        if (box is { Left: double left, Width: double width })
        {
          (rect[0], rect[2]) = (left, width);
        }
      }
      placed.Add(new Placed(item.Id, name, owner, rect)
      {
        Kind = item.Kind,
        Rotate = item.Rotate % 360,
        Grown = measured.GetValueOrDefault((slide.Id, item.Id))?.Height is not null,
        HasText = item.Paragraphs?.Any(paragraph => !string.IsNullOrWhiteSpace(paragraph.PlainText)) == true,
        LeftInset = item.Insets[0],
        Sides = AnchoredSides(item),
        Ink = measured.GetValueOrDefault((slide.Id, item.Id))?.Ink,
        Tail = item.Properties.TryGetValue("tail", out Resolved? tail) ? (double[])tail.Value : null,
        Hulls = ShapeHulls(item, rect)
      });
    }
    return placed;
  }

  /// <summary>Convex polygon decomposition in slide coordinates for non-rectangular shapes, matching
  /// <c>shapes.js</c>; null for rectangles and non-shape elements so bounding-box overlap stays on the fast path.
  /// </summary>
  private static (double X, double Y)[][]? ShapeHulls(SceneItem item, double[] rect)
  {
    if (item.Kind != "shape" || !item.Properties.TryGetValue("shape", out Resolved? resolved) ||
      resolved.Value is not string shape || shape is "rectangle" or "callout" or "brace" or "bracket")
    {
      return null;
    }
    double left = Math.Min(rect[0], rect[0] + rect[2]);
    double top = Math.Min(rect[1], rect[1] + rect[3]);
    double width = Math.Abs(rect[2]);
    double height = Math.Abs(rect[3]);
    if (width <= 0 || height <= 0)
    {
      return null;
    }
    double? Adjust(string key) => item.Properties.TryGetValue($"adjust.{key}", out Resolved? value)
      ? Convert.ToDouble(value.Value) : null;
    double shorter = Math.Min(width, height);
    (double X, double Y)[][]? local = shape switch
    {
      "rounded_rectangle" => RoundedRectangleHull(width, height,
        Math.Clamp(Adjust("corner") ?? shorter * 0.16667, 0, shorter / 2)),
      "ellipse" => [EllipseHull(width, height)],
      "diamond" => [[(width / 2, 0), (width, height / 2), (width / 2, height), (0, height / 2)]],
      "parallelogram" => ParallelogramHull(width, height, Math.Clamp(Adjust("slant") ?? shorter * 0.25, 0, width)),
      "trapezoid" => TrapezoidHull(width, height, Math.Clamp(Adjust("slant") ?? shorter * 0.25, 0, width / 2)),
      "pentagon" =>
      [
        [(width / 2, 0), (width, height * 0.38197), (width * 0.80902, height), (width * 0.19098, height),
          (0, height * 0.38197)]
      ],
      "hexagon" => HexagonHull(width, height, Math.Clamp(shorter * 0.25, 0, width / 2)),
      _ => DirectionalHulls(shape, width, height,
        item.Properties.TryGetValue("direction", out Resolved? direction) ? (string)direction.Value
          : shape is "triangle" or "right_triangle" ? "up" : "right",
        Adjust)
    };
    if (local is null)
    {
      return null;
    }
    string? flip = item.Properties.TryGetValue("flip", out Resolved? flipped) ? (string)flipped.Value : null;
    return [.. local.Select(polygon => polygon.Select(point =>
    {
      (double x, double y) = flip switch
      {
        "horizontal" => (width - point.X, point.Y),
        "vertical" => (point.X, height - point.Y),
        _ => point
      };
      return (left + x, top + y);
    }).ToArray())];
  }

  private static (double X, double Y)[][]? RoundedRectangleHull(double width, double height, double radius)
  {
    if (radius <= 0)
    {
      return null;
    }
    const int steps = 4;
    var points = new List<(double X, double Y)>(steps * 4 + 4);
    void Corner((double X, double Y) p0, (double X, double Y) p1, (double X, double Y) p2)
    {
      for (int step = 0; step <= steps; step++)
      {
        double t = (double)step / steps;
        double u = 1 - t;
        points.Add((u * u * p0.X + 2 * u * t * p1.X + t * t * p2.X,
          u * u * p0.Y + 2 * u * t * p1.Y + t * t * p2.Y));
      }
    }
    Corner((width - radius, 0), (width, 0), (width, radius));
    Corner((width, height - radius), (width, height), (width - radius, height));
    Corner((radius, height), (0, height), (0, height - radius));
    Corner((0, radius), (0, 0), (radius, 0));
    return [[.. points]];
  }

  private static (double X, double Y)[] EllipseHull(double width, double height)
  {
    const int segments = 48;
    (double rx, double ry) = (width / 2, height / 2);
    return [.. Enumerable.Range(0, segments).Select(step =>
    {
      double angle = 2 * Math.PI * step / segments;
      return (rx + rx * Math.Cos(angle), ry + ry * Math.Sin(angle));
    })];
  }

  private static (double X, double Y)[][]? ParallelogramHull(double width, double height, double slant)
  {
    return slant <= 0 ? null : [[(slant, 0), (width, 0), (width - slant, height), (0, height)]];
  }

  private static (double X, double Y)[][]? TrapezoidHull(double width, double height, double slant)
  {
    return slant <= 0 ? null : [[(0, height), (slant, 0), (width - slant, 0), (width, height)]];
  }

  private static (double X, double Y)[][] HexagonHull(double width, double height, double inset)
  {
    return [[(inset, 0), (width - inset, 0), (width, height / 2), (width - inset, height), (inset, height),
      (0, height / 2)]];
  }

  private static (double X, double Y)[][]? DirectionalHulls(string shape, double width, double height, string direction,
    Func<string, double?> adjust)
  {
    bool along = direction is "right" or "left";
    (double length, double thickness) = along ? (width, height) : (height, width);
    double shorter = Math.Min(length, thickness);
    (double U, double V)[][]? parts;
    switch (shape)
    {
      case "triangle":
        parts = [[(0, 0), (length, thickness / 2), (0, thickness)]];
        break;
      case "right_triangle":
        parts = [[(length, 0), (0, 0), (0, thickness)]];
        break;
      case "chevron":
      {
        double point = Math.Clamp(adjust("point") ?? shorter * 0.5, 0, length);
        parts = point >= length
          ? []
          : [
              [(0, 0), (length - point, 0), (length, thickness / 2), (point, thickness / 2)],
              [(point, thickness / 2), (length, thickness / 2), (length - point, thickness), (0, thickness)]
            ];
        break;
      }
      case "home_plate":
      {
        double point = Math.Clamp(adjust("point") ?? shorter * 0.5, 0, length);
        parts = [[(0, 0), (length - point, 0), (length, thickness / 2), (length - point, thickness), (0, thickness)]];
        break;
      }
      case "arrow":
      {
        double point = Math.Clamp(adjust("point") ?? shorter * 0.5, 0, length);
        double top = thickness / 4;
        double bottom = thickness * 3 / 4;
        var list = new List<(double U, double V)[]>();
        if (length - point > 0)
        {
          list.Add([(0, top), (length - point, top), (length - point, bottom), (0, bottom)]);
        }
        if (point > 0)
        {
          list.Add([(length - point, 0), (length, thickness / 2), (length - point, thickness)]);
        }
        parts = [.. list];
        break;
      }
      default:
        return null;
    }
    return [.. parts.Select(polygon => polygon.Select(point => direction switch
    {
      "left" => (width - point.U, point.V),
      "down" => (point.V, point.U),
      "up" => (point.V, height - point.U),
      _ => (point.U, point.V)
    }).ToArray())];
  }

  /// <summary>Points along an arc's curve, a degree of its sweep apart, which its frame, the whole ellipse, can far
  /// exceed.</summary>
  private static double[][] ArcPoints(double[] frame, double from, double to)
  {
    (double a, double b) = (frame[2] / 2, frame[3] / 2);
    double sweep = ((to - from) % 360 + 360) % 360;
    return [.. Enumerable.Range(0, 361).Select(step =>
    {
      double angle = (from + sweep * step / 360) * Math.PI / 180;
      double radius = a * b / Math.Sqrt(Math.Pow(b * Math.Cos(angle), 2) + Math.Pow(a * Math.Sin(angle), 2));
      return new[] { frame[0] + a + radius * Math.Cos(angle), frame[1] + b + radius * Math.Sin(angle) };
    })];
  }

  /// <summary>The sides of a text box with no fill or outline that its text lines up on: the side its paragraphs
  /// align to and the one it's anchored to, since the frame's other edges are invisible and its text ragged against
  /// them. Null for a box that draws, whose every edge shows.</summary>
  private static HashSet<string>? AnchoredSides(SceneItem item)
  {
    if (item.Paragraphs is null || item.Kind == "table" || item.HasFill || item.HasStroke)
    {
      return null;
    }
    var sides = new HashSet<string>();
    foreach (SceneParagraph paragraph in item.Paragraphs)
    {
      string align = paragraph.Align;
      sides.UnionWith(align switch
      {
        "center" => [],
        "justify" => ["left", "right"],
        _ => [align]
      });
    }
    if (item.Valign != "middle")
    {
      sides.Add(item.Valign);
    }
    return sides;
  }

  /// <summary>Areas the slide's layout defines or an item on the slide frames itself with; theme-wide areas a layout
  /// never uses are not alignment targets on that slide.</summary>
  private static List<Placed> Areas(Theme theme, Slide slide, SlideScene scene)
  {
    Layout layout = theme.Layouts[slide.Layout];
    HashSet<string> used = scene.Items
      .Select(item => item.Frame?.Area)
      .OfType<string>()
      .ToHashSet(StringComparer.Ordinal);
    return theme.AreasOf(layout)
      .Where(entry => entry.Owner == "layout" || used.Contains(entry.Name))
      .Select(entry => new Placed(entry.Name, $"the {entry.Name} area", "area", entry.Area.Rect))
      .ToList();
  }

  #endregion

  #region Consistency

  public static List<Finding> Consistency(Presentation presentation)
  {
    return Consistency(presentation, new Scenes(presentation));
  }

  private static List<Finding> Consistency(Presentation presentation, Scenes scenes)
  {
    var findings = new List<Finding>();
    // Only the deck as drawn sets what the rest of it agrees on, so variants of one slide don't outvote it.
    List<Slide> slides = presentation.Slides.Where(slide => slide.Error is null).ToList();
    List<Slide> offered = presentation.Offered.Where(slide => slide.Error is null).ToList();
    findings.AddRange(offered.SelectMany(slide => Moved(presentation, slide)));
    findings.AddRange(Sizes(presentation, slides, scenes));
    findings.AddRange(RepeatedOneOffs(slides));
    findings.AddRange(offered.SelectMany(slide => Totals(presentation, slide, scenes)));
    return findings;
  }

  /// <summary>A total whose value isn't what its stack adds up to, to within the last digit its labels show, since the
  /// CSV holds both and nothing else keeps them in step.</summary>
  private static IEnumerable<Finding> Totals(Presentation presentation, Slide slide, Scenes scenes)
  {
    SlideScene scene = scenes.Of(slide);
    foreach (SceneItem item in scene.Items.Where(item => item.Chart is not null))
    {
      Chart chart = item.Chart!;
      if (chart.Type == "waterfall" && WaterfallTotals(presentation, slide, item) is Finding finding)
      {
        yield return finding;
      }
      foreach (ChartSeries total in chart.Series.Where(series =>
        chart.SeriesOptions.GetValueOrDefault(series.Name)?.Type == "total"))
      {
        List<ChartSeries> stack = chart.Series.Where(series => chart.SeriesOptions.GetValueOrDefault(series.Name)?.Type
          is null).ToList();
        var off = new List<(string Category, double Value, double Sum)>();
        for (int point = 0; point < chart.Categories.Count; point++)
        {
          if (item.SeriesLabelShow(total.Name, chart.Categories[point]) == "none")
          {
            continue;
          }
          NumberFormat? format = item.SeriesLabelFormat(total.Name, chart.Categories[point]) is string name
            ? presentation.Theme.Styles.Formats[name]
            : null;
          double tolerance = format is null ? 1e-9 : 0.5 * Math.Pow(10, -(format.Decimals ?? 0)) / (format.Scale ?? 1);
          double sum = stack.Sum(series => series.Values[point] ?? 0);
          if (total.Values[point] is double value && Math.Abs(value - sum) > tolerance + 1e-9)
          {
            off.Add((chart.Categories[point], value, sum));
          }
        }
        if (off.Count == 0)
        {
          continue;
        }
        (string category, double first, double stacked) = off[0];
        yield return new Finding("warning", "consistency", $"{slide.Id}/{item.Id}",
          $"{total.Name} is {Plain(first)} in {category}, where its stack adds up to {Plain(stacked)}" +
          (off.Count > 1 ? $", and {off.Count - 1} more like it" : "") + $", in {chart.Source}")
        {
          Slide = slide.Id
        };
      }
    }
  }

  /// <summary>A waterfall's total that isn't where the bars since the total before it end, to within the last digit its
  /// labels show. A total with no bars before it, such as the first, sets the level the bars after it start from.
  /// </summary>
  private static Finding? WaterfallTotals(Presentation presentation, Slide slide, SceneItem item)
  {
    Chart chart = item.Chart!;
    ChartSeries series = chart.Series[0];
    var off = new List<(string Category, double Value, double Level)>();
    double level = 0;
    bool stepped = false;
    for (int point = 0; point < series.Values.Count; point++)
    {
      if (series.Values[point] is not double value)
      {
        continue;
      }
      string category = chart.Categories[point];
      if (!chart.Totals.Contains(category))
      {
        level += value;
        stepped = true;
        continue;
      }
      string? name = item.SeriesLabelFormat(series.Name, category);
      NumberFormat? format = name is null ? null : presentation.Theme.Styles.Formats[name];
      double tolerance = format is null ? 1e-9 : 0.5 * Math.Pow(10, -(format.Decimals ?? 0)) / (format.Scale ?? 1);
      if (stepped && Math.Abs(value - level) > tolerance + 1e-9)
      {
        off.Add((category, value, level));
      }
      level = value;
      stepped = false;
    }
    if (off.Count == 0)
    {
      return null;
    }
    (string first, double written, double reached) = off[0];
    return new Finding("warning", "consistency", $"{slide.Id}/{item.Id}",
      $"{first} is {Plain(written)}, where the bars before it come to {Plain(reached)}" +
      (off.Count > 1 ? $", and {off.Count - 1} more like it" : "") + $", in {chart.Source}")
    {
      Slide = slide.Id
    };
  }

  /// <summary>A title or placeholder the slide moves from where its layout puts it.</summary>
  private static IEnumerable<Finding> Moved(Presentation presentation, Slide slide)
  {
    Theme theme = presentation.Theme;
    Layout layout = theme.Layouts[slide.Layout];
    var placed = new List<(string Id, string Name, Placeholder? Own)> { ("title", "the title", slide.Title) };
    placed.AddRange(slide.Placeholders.Select(pair => (pair.Key, pair.Key, (Placeholder?)pair.Value)));
    foreach ((string id, string name, Placeholder? own) in placed)
    {
      Frame? inherited = theme.PlaceholderFrame(layout, id).Frame;
      if (own?.Frame is not { } frame || inherited is null || frame.Rect.SequenceEqual(inherited.Rect))
      {
        continue;
      }
      yield return new Finding("warning", "consistency", $"{slide.Id}/{id}",
        $"{name} sits at {Numbers(frame.Rect)}, not at {Numbers(inherited.Rect)} where layout {slide.Layout} puts " +
        "it")
      {
        Slide = slide.Id
      };
    }
  }

  /// <summary>Text of one kind at a size on one slide that the rest of the presentation agrees on another size for.
  /// The kind is everything that decides a size without a one-off: the box's style, level, and paragraph style, and
  /// the layout when it sets the size.
  /// </summary>
  private static IEnumerable<Finding> Sizes(Presentation presentation, List<Slide> slides, Scenes scenes)
  {
    var seen = new List<Sized>();
    foreach (Slide slide in slides)
    {
      Layout? layout = presentation.Theme.Layouts.GetValueOrDefault(slide.Layout);
      foreach (SceneItem item in scenes.Of(slide).Items.Where(item => item.Owner == "slide"))
      {
        foreach (SceneParagraph paragraph in item.Paragraphs ?? [])
        {
          if (!paragraph.Properties.TryGetValue("size", out Resolved? size) || paragraph.Runs.Count == 0)
          {
            continue;
          }
          string? style = item.Properties.TryGetValue("style", out Resolved? boxStyle) ? (string)boxStyle.Value : null;
          Placeholder? layoutLevel = item.Role == "title"
            ? layout?.Title
            : layout?.Placeholders.GetValueOrDefault(item.Id);
          string? sizedBy = layoutLevel is not null && size.Origin?.File == layoutLevel.Origin.File ? slide.Layout : null;
          (string kind, string label) = item.Role switch
          {
            "title" => ($"title/{style}/{sizedBy}", "the title"),
            "placeholder" => ($"placeholder/{item.Id}/{style}/{sizedBy}", item.Id),
            _ => ($"{item.Kind}/{style}/{paragraph.Level}/{paragraph.Style}",
              $"{paragraph.Style ?? style ?? "body"} text" + (paragraph.Level > 0 ? $" at level {paragraph.Level}" : ""))
          };
          seen.Add(new Sized(kind, label, slide.Id, item.Id, (double)size.Value));
        }
      }
    }
    var reported = new HashSet<(string, string)>();
    foreach (IGrouping<string, Sized> group in seen.GroupBy(entry => entry.Kind))
    {
      Dictionary<double, HashSet<string>> slidesBySize = group
        .GroupBy(entry => entry.Size)
        .ToDictionary(sizes => sizes.Key, sizes => sizes.Select(entry => entry.Slide).ToHashSet());
      (double usual, HashSet<string> agreeing) = slidesBySize.MaxBy(pair => pair.Value.Count);
      foreach (Sized entry in group.Where(entry => entry.Size != usual))
      {
        bool alone = slidesBySize[entry.Size].Count == 1;
        int others = agreeing.Count(id => id != entry.Slide);
        if (!alone || others < Agreeing || !reported.Add((entry.Slide, entry.Id)))
        {
          continue;
        }
        yield return new Finding("warning", "consistency", $"{entry.Slide}/{entry.Id}",
          $"{entry.Label} at {Points(entry.Size)}pt, where {others} other slides have it at {Points(usual)}pt")
        {
          Slide = entry.Slide
        };
      }
    }
  }

  /// <summary>The same one-off formatting on several slides or elements, which wants to be a style. Only what a style
  /// can hold counts, excluding alignment-only overrides.</summary>
  private static IEnumerable<Finding> RepeatedOneOffs(List<Slide> slides)
  {
    var seen = new List<OneOff>();
    void Add(TextProperties properties, string[] keys, Slide slide, string id, Element? box = null)
    {
      List<string> text = keys.Where(properties.Origins.ContainsKey).ToList();
      List<string> boxSet = box is null ? [] : BoxOneOffs(box).ToList();
      if (boxSet.Count == 0 && text.All(key => key is "align" or "valign"))
      {
        return;
      }
      List<string> set = text
        .Select(key => $"{key}: {Display(properties.Get(key)!)}")
        .Concat(boxSet)
        .ToList();
      seen.Add(new OneOff(string.Join(", ", set), box?.Style, slide.Id, id));
    }
    foreach (Slide slide in slides)
    {
      if (slide.Title is not null)
      {
        Add(slide.Title.Properties, TextProperties.Style, slide, "title");
      }
      foreach ((string name, Placeholder placeholder) in slide.Placeholders)
      {
        Add(placeholder.Properties, TextProperties.Style, slide, name);
      }
      foreach (Element element in slide.Elements)
      {
        Add(element.Properties, TextProperties.Named, slide, element.Id,
          element.Kind is "text" or "shape" ? element : null);
        IEnumerable<Run> runs = (element.Text ?? []).SelectMany(paragraph => paragraph.Runs);
        foreach (TextProperties properties in runs.Select(run => run.Properties).OfType<TextProperties>())
        {
          Add(properties, TextProperties.Character, slide, element.Id);
        }
      }
    }
    // Boxes in different styles that happen to share a color are different things, not one style waiting to be named.
    foreach (IGrouping<(string Formatting, string? Style), OneOff> group in
      seen.GroupBy(entry => (entry.Formatting, entry.Style)))
    {
      List<string> on = group.Select(entry => entry.Slide).Distinct().ToList();
      List<OneOff> elements = group.DistinctBy(entry => (entry.Slide, entry.Id)).ToList();
      if (on.Count < RepeatedOn && elements.Count < RepeatedOn)
      {
        continue;
      }
      OneOff first = group.First();
      string where = on.Count >= RepeatedOn
        ? $"{on.Count} slides, {string.Join(", ", on)}"
        : on.Count == 1
          ? $"{elements.Count} elements of {first.Slide} ({Listed(elements.Select(entry => entry.Id))})"
          : $"{elements.Count} elements ({Listed(elements.Select(entry => $"{entry.Slide}/{entry.Id}"))})";
      yield return new Finding("warning", "consistency", $"{first.Slide}/{first.Id}",
        $"the same one-off formatting ({group.Key.Formatting}) is on {where}; name a style for it in styles.yaml")
      {
        Slide = first.Slide
      };
    }
  }

  private static string Listed(IEnumerable<string> names)
  {
    List<string> all = names.ToList();
    return all.Count <= 5 ? string.Join(", ", all) : $"{string.Join(", ", all.Take(3))}, and {all.Count - 3} more";
  }

  /// <summary>What a text box or shape sets of itself that a style could hold instead.</summary>
  private static IEnumerable<string> BoxOneOffs(Element element)
  {
    if (element.Fill is not null)
    {
      yield return $"fill: {element.Fill}";
    }
    if (element.Stroke is { } stroke)
    {
      if (stroke.None == true)
      {
        yield return "stroke: none";
      }
      foreach ((string key, object? value) in new (string, object?)[]
        { ("color", stroke.Color), ("width", stroke.Width), ("dash", stroke.Dash) })
      {
        if (value is not null)
        {
          yield return $"stroke.{key}: {Display(value)}";
        }
      }
    }
    if (element.Shadow is { } shadow)
    {
      if (shadow.None == true)
      {
        yield return "shadow: none";
      }
      foreach ((string key, object? value) in new (string, object?)[]
      {
        ("color", shadow.Color), ("opacity", shadow.Opacity), ("blur", shadow.Blur), ("distance", shadow.Distance),
        ("angle", shadow.Angle)
      })
      {
        if (value is not null)
        {
          yield return $"shadow.{key}: {Display(value)}";
        }
      }
    }
    if (element.Opacity is double opacity)
    {
      yield return $"opacity: {Display(opacity)}";
    }
  }

  private record Sized(string Kind, string Label, string Slide, string Id, double Size);

  private record OneOff(string Formatting, string? Style, string Slide, string Id);

  #endregion

  #region Picks

  /// <summary>Every open pick, which waits on the reviewer, or offers too few variants to choose between or more than
  /// are worth reading, every slide the reviewer rejected, which waits on its redo or, once changed, on its mark's
  /// deletion, and a picks file git doesn't track.</summary>
  public static List<Finding> Picks(Presentation presentation)
  {
    List<Finding> findings = Untracked(presentation, "picks",
    [
      (PickFile.Name, "a pick resolved from it leaves no record"),
      (PickFile.ResolvedName, "the picks resolved in it have no history")
    ]);
    foreach (Pick pick in presentation.Picks)
    {
      Slide? placed = presentation.Slides.FirstOrDefault(slide => slide.Pick == pick.Id);
      string variants = string.Join(", ", PickFile.Slides(pick));
      (string level, string problem) = pick.Variants.Count < 2
        ? ("error", $"pick {pick.Id} offers only {variants}; offer two or three variants, or list the slide in slides")
        : pick.Variants.Count > 3
        ? ("error", $"pick {pick.Id} offers {pick.Variants.Count} variants, {variants}; offer the three most " +
          "different at most")
        : placed is null
          ? ("warning", $"pick {pick.Id} isn't in slides; write - pick: {pick.Id} where its slide goes")
          : ("warning", $"pick {pick.Id} waits on the reviewer to keep one of {variants}; the export draws " +
            $"{pick.Variants[0].Slide}");
      findings.Add(new Finding(level, "picks", placed?.Id ?? pick.Id, problem)
      {
        Slide = placed?.Id,
        File = pick.Origin.File,
        Line = pick.Origin.Line,
        Topic = "picks"
      });
    }
    foreach (Slide slide in presentation.Offered.Where(slide => slide.Rejected is not null))
    {
      Rejection rejected = slide.Rejected!;
      string why = rejected.Why is null ? "" : $": {rejected.Why}";
      string message = PickFile.ChangedSinceRejected(presentation, slide)
        ? $"{slide.Id} has changed since it was rejected in pick {rejected.Pick}{why}; if this is the redo, delete " +
          $"rejected: {rejected.Pick}"
        : $"{slide.Id} was rejected in pick {rejected.Pick}{why}; redo it, then delete rejected: {rejected.Pick}";
      findings.Add(new Finding("warning", "picks", slide.Id, message)
      {
        Slide = slide.Id,
        File = slide.Origin.File,
        Line = slide.Origin.Line,
        Topic = "picks"
      });
    }
    return findings;
  }

  #endregion

  #region Export

  /// <summary>What the PowerPoint export can't reproduce, from the gaps the exporter reports and the charts as the
  /// headless page drew them.</summary>
  public static List<Finding> Export(Presentation presentation, Measurement? measurement = null)
  {
    return Export(presentation, measurement, new Scenes(presentation));
  }

  private static List<Finding> Export(Presentation presentation, Measurement? measurement, Scenes scenes)
  {
    var findings = new List<Finding>();
    var candidates = new List<Candidate>();
    foreach (Slide slide in presentation.Slides.Where(slide => slide.Error is null))
    {
      if (presentation.Theme.Layouts.TryGetValue(slide.Layout, out Layout? layout))
      {
        foreach (string gap in ExportGaps.ForSlide(slide, layout))
        {
          findings.Add(new Finding("warning", "export", slide.Id, gap) { Slide = slide.Id });
        }
      }
      foreach (SceneItem item in scenes.Of(slide).Items)
      {
        ChartMeasure? chart = measurement?.Charts?.FirstOrDefault(chart => chart.Slide == slide.Id &&
          chart.Id == item.Id);
        foreach (string gap in ExportGaps.ForItem(item, presentation.Theme).Distinct(StringComparer.Ordinal)
          .Concat(chart is null ? [] : Clipped(chart)))
        {
          string key = item.Owner == "slide" ? $"{slide.Id}/{item.Id}/{gap}" : $"{item.Owner}/{item.Id}/{gap}";
          candidates.Add(new Candidate(key, item.Owner,
            new Finding("warning", "export", $"{slide.Id}/{item.Id}", gap) { Slide = slide.Id }, 0));
        }
      }
    }
    findings.AddRange(Collapse(candidates));
    return findings;
  }

  private static IEnumerable<string> Clipped(ChartMeasure chart)
  {
    List<string> clipped = chart.Labels.Where(label => label.Clipped).Select(label => label.Text).Distinct().ToList();
    if (clipped.Count > 0)
    {
      string labels = clipped.Count == 1 ? $"axis label {clipped[0]}, so it cuts it"
        : $"axis labels {string.Join(", ", clipped.SkipLast(1))} and {clipped[^1]}, so it cuts them";
      yield return $"PowerPoint can't narrow a chart's plot to fit its {labels} off at its edge";
    }
  }

  #endregion

  #region Shared

  /// <summary>A finding and the key that makes it one: a theme or layout element is the same on every slide showing
  /// it, so its findings collapse into one named by its first slide. The largest <c>Worst</c> leads the group.
  /// </summary>
  private record Candidate(string Key, string Owner, Finding Finding, double Worst);

  /// <summary>Messages carry an optional <c>{…}</c> phrase, kept only when a group spans several slides.</summary>
  private static List<Finding> Collapse(List<Candidate> candidates)
  {
    var findings = new List<Finding>();
    foreach (IGrouping<string, Candidate> group in candidates.GroupBy(candidate => candidate.Key))
    {
      Candidate first = group.First();
      Candidate worst = group.MaxBy(candidate => candidate.Worst)!;
      int count = group.Select(candidate => candidate.Finding.Slide).Distinct().Count();
      string message = Optional(worst.Finding.Message, count > 1);
      if (count > 1)
      {
        message += $", on {count} slides from the {first.Owner}";
      }
      findings.Add(first.Finding with { Message = message });
    }
    return findings;
  }

  private static string Optional(string message, bool keep)
  {
    int open = message.IndexOf('{');
    int close = message.IndexOf('}');
    if (open < 0 || close < open)
    {
      return message;
    }
    return message[..open] + (keep ? message[(open + 1)..close] : "") + message[(close + 1)..];
  }

  private static string Plain(double number)
  {
    return Math.Round(number, 9).ToString(CultureInfo.InvariantCulture);
  }

  private static string Display(object value)
  {
    return value switch
    {
      double number => Points(number),
      bool flag => flag ? "true" : "false",
      double[] numbers => Numbers(numbers),
      _ => value.ToString() ?? ""
    };
  }

  private static string Points(double value)
  {
    return Math.Round(value, 1).ToString(CultureInfo.InvariantCulture);
  }

  private static string Percent(double scale)
  {
    return scale.ToString("0%", CultureInfo.InvariantCulture);
  }

  private static string Numbers(double[] numbers)
  {
    return $"[{string.Join(", ", numbers.Select(Points))}]";
  }

  /// <summary>A side of a box, or where a line is: <c>point</c> for an end along the line, which meets anything, and
  /// <c>across</c> for the height of a horizontal line or the x of a vertical one, which only lines up with other
  /// lines, since it is the line's centre rather than an edge.</summary>
  private record Edge(string Name, bool Vertical, double At, string Side)
  {
    public bool Matches(Edge other)
    {
      if (Vertical != other.Vertical)
      {
        return false;
      }
      if (Side == "across" || other.Side == "across")
      {
        return Side is "across" or "point" && other.Side is "across" or "point";
      }
      return Side == other.Side || Side == "point" || other.Side == "point";
    }
  }

  /// <summary>An item's rectangle on one slide, a line's between its endpoints, or an area's.</summary>
  private record Placed(string Id, string Name, string Owner, double[] Rect)
  {
    public double[][]? Line { get; init; }
    /// <summary>An arc, placed by the rectangle its curve sweeps, with no edges to align.</summary>
    public bool Curve { get; init; }
    /// <summary>Points along a line or arc, a point or so apart, for what it runs through.</summary>
    public double[][]? Path { get; init; }
    /// <summary>A text box's lines of text as measured, each <c>[x, y, w, h]</c>.</summary>
    public double[][]? Ink { get; init; }
    public double[]? Tail { get; init; }
    /// <summary>Convex polygon decomposition in slide coordinates for non-rectangular shapes; null for rectangles.
    /// </summary>
    public (double X, double Y)[][]? Hulls { get; init; }
    public string? Kind { get; init; }
    public double Rotate { get; init; }
    /// <summary>A <c>grow</c> box's bottom follows its text rather than a number anyone wrote.</summary>
    public bool Grown { get; init; }
    public bool HasText { get; init; }
    public double LeftInset { get; init; }
    /// <summary>The only sides whose edges show, for text with nothing drawn around it; null for all four.</summary>
    public HashSet<string>? Sides { get; init; }

    public bool IsLine => Line is not null || Curve;
    public bool Shows(string side) => Sides?.Contains(side) != false;
    public bool HasHorizontalCentre => Sides is null || (!Sides.Contains("left") && !Sides.Contains("right"));
    public bool Rotated => Rotate != 0;
    public double Left => Math.Min(Rect[0], Rect[0] + Rect[2]);
    public double Top => Math.Min(Rect[1], Rect[1] + Rect[3]);
    public double Right => Math.Max(Rect[0], Rect[0] + Rect[2]);
    public double Bottom => Math.Max(Rect[1], Rect[1] + Rect[3]);
    public double Width => Right - Left;
    public double Height => Bottom - Top;

    /// <summary>Whether the two share a centre in x for vertical edges, in y for horizontal ones.</summary>
    public bool Centred(Placed other, bool vertical)
    {
      double centre = vertical ? Left + Right : Top + Bottom;
      double otherCentre = vertical ? other.Left + other.Right : other.Top + other.Bottom;
      return Math.Abs(centre - otherCentre) / 2 <= Meets;
    }

    /// <summary>How far the item draws: the rotated box's bounds, and a callout's tail.</summary>
    public (double Left, double Top, double Right, double Bottom) Reach
    {
      get
      {
        double radians = Rotate * Math.PI / 180;
        double halfWidth = (Math.Abs(Rect[2] * Math.Cos(radians)) + Math.Abs(Rect[3] * Math.Sin(radians))) / 2;
        double halfHeight = (Math.Abs(Rect[2] * Math.Sin(radians)) + Math.Abs(Rect[3] * Math.Cos(radians))) / 2;
        (double x, double y) = ((Left + Right) / 2, (Top + Bottom) / 2);
        (double left, double top, double right, double bottom) = (x - halfWidth, y - halfHeight, x + halfWidth,
          y + halfHeight);
        if (Tail is [double tailX, double tailY])
        {
          (left, top, right, bottom) = (Math.Min(left, tailX), Math.Min(top, tailY), Math.Max(right, tailX),
            Math.Max(bottom, tailY));
        }
        return (left, top, right, bottom);
      }
    }

    public bool Contains(Placed other)
    {
      return other.Left >= Left - Meets && other.Top >= Top - Meets && other.Right <= Right + Meets &&
        other.Bottom <= Bottom + Meets;
    }

    public IEnumerable<Edge> Edges()
    {
      if (Line is [double[] start, double[] end])
      {
        string x = start[0] == end[0] ? "across" : "point";
        string y = start[1] == end[1] ? "across" : "point";
        yield return new Edge("start", true, start[0], x);
        yield return new Edge("start", false, start[1], y);
        yield return new Edge("end", true, end[0], x);
        yield return new Edge("end", false, end[1], y);
        yield break;
      }
      if (Curve)
      {
        yield break;
      }
      if (Shows("left"))
      {
        yield return new Edge("left edge", true, Left, "left");
      }
      if (Shows("right"))
      {
        yield return new Edge("right edge", true, Right, "right");
      }
      if (Shows("top"))
      {
        yield return new Edge("top edge", false, Top, "top");
      }
      if (!Grown && Shows("bottom"))
      {
        yield return new Edge("bottom edge", false, Bottom, "bottom");
      }
    }

    /// <summary>A finding on this item; a pair of theme or layout items collapses across slides like one item.
    /// </summary>
    public Candidate Report(Slide slide, string check, string kind, string message, Placed? other = null)
    {
      bool shared = Owner is "theme" or "layout" && (other is null || other.Owner is "theme" or "layout");
      string owner = Owner == "layout" || other?.Owner == "layout" ? "layout" : Owner;
      string key = shared ? $"{check}/{Id}" : $"{check}/{slide.Id}/{Id}";
      return new Candidate(key, owner,
        new Finding("warning", kind, $"{slide.Id}/{Id}", message) { Slide = slide.Id }, 0);
    }
  }

  #endregion


}