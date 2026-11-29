using System.Reflection;
using System.Text;

namespace Pintura;

/// <summary>The format's topics, packaged from docs/topics so the binary prints the docs it was built with.</summary>
public static class Documentation
{
  public static readonly string[] Topics =
  [
    "presentations", "themes", "styles", "colors", "layouts", "slides", "text", "shapes", "charts", "tables", "books",
    "checks", "comments", "picks"
  ];

  public static void Write(string topic, TextWriter writer, string? section = null)
  {
    string name = topic.Length == 0 ? "index" : topic;
    Assembly assembly = typeof(Documentation).Assembly;
    using Stream stream = assembly.GetManifestResourceStream($"Pintura.Docs.{name}.md")
      ?? throw new InvalidOperationException($"Packaged documentation '{name}' is missing.");
    using var reader = new StreamReader(stream);
    string content = reader.ReadToEnd().TrimEnd();
    if (section is null)
    {
      writer.WriteLine(content);
      return;
    }

    List<Section> sections = Sections(content);
    string query = Slug(section);
    if (query.Length > 0)
    {
      List<Section> exact = [.. sections.Where(candidate => candidate.Slug == query)];
      if (exact.Count == 1)
      {
        writer.WriteLine(exact[0].Body);
        return;
      }
      List<Section> matches = [.. sections.Where(candidate => candidate.Slug.Contains(query, StringComparison.Ordinal))];
      if (matches.Count == 1)
      {
        writer.WriteLine(matches[0].Body);
        return;
      }
      if (matches.Count > 1)
      {
        throw new ArgumentException($"Section '{section}' in '{name}' matches multiple sections: " +
          $"{string.Join(", ", matches.Select(candidate => candidate.Slug))}.");
      }
    }
    throw new ArgumentException($"Unknown section '{section}' in '{name}'. Available: " +
      $"{string.Join(", ", sections.Select(candidate => candidate.Slug))}.");
  }

  private static List<Section> Sections(string content)
  {
    string[] lines = content.ReplaceLineEndings("\n").Split('\n');
    var sections = new List<Section>();
    bool inFence = false;
    string? heading = null;
    int start = 0;

    for (int index = 0; index < lines.Length; index++)
    {
      string line = lines[index];
      if (line.StartsWith("```", StringComparison.Ordinal))
      {
        inFence = !inFence;
        continue;
      }
      if (!inFence && line.StartsWith("## ", StringComparison.Ordinal))
      {
        if (heading is not null)
        {
          sections.Add(new Section(Slug(heading), string.Join('\n', lines[start..index]).TrimEnd()));
        }
        heading = line[3..].Trim();
        start = index;
      }
    }
    if (heading is not null)
    {
      sections.Add(new Section(Slug(heading), string.Join('\n', lines[start..]).TrimEnd()));
    }
    return sections;
  }

  private static string Slug(string text)
  {
    var builder = new StringBuilder(text.Length);
    bool dash = false;
    foreach (char character in text)
    {
      if (char.IsLetterOrDigit(character))
      {
        if (dash && builder.Length > 0)
        {
          builder.Append('-');
        }
        builder.Append(char.ToLowerInvariant(character));
        dash = false;
      }
      else
      {
        dash = true;
      }
    }
    return builder.ToString();
  }

  private readonly record struct Section(string Slug, string Body);


}