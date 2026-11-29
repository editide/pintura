using System.Text.Json;
using Shouldly;
using Xunit;

namespace Pintura.Tests;

public class CommandLineTests
{
  [Fact]
  public void Element_takes_a_slide_and_an_id()
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse(["deck", "--element", "revenue", "takeaway", "--json"]);

    // Assert
    options.Root.ShouldBe("deck");
    options.Command.ShouldBe(HeadlessCommand.Element);
    options.Slide.ShouldBe("revenue");
    options.Element.ShouldBe("takeaway");
    options.Json.ShouldBeTrue();
  }

  [Theory]
  [InlineData("--check --json", HeadlessCommand.Check, null, null, true, false)]
  [InlineData("deck --comments --json", HeadlessCommand.Comments, null, null, true, false)]
  [InlineData("deck --screenshot all --output sheet.png", HeadlessCommand.Screenshot, "all", "sheet.png", false, false)]
  [InlineData("deck --port 5000 --no-open", null, null, null, false, true)]
  public void Options_parse_into_what_they_name(string arguments, HeadlessCommand? command, string? slide,
    string? output, bool json, bool noOpen)
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse(arguments.Split(' '));

    // Assert
    options.Command.ShouldBe(command);
    options.Slide.ShouldBe(slide);
    options.Output.ShouldBe(output);
    options.Json.ShouldBe(json);
    options.NoOpen.ShouldBe(noOpen);
  }

  [Fact]
  public void Slides_narrow_an_export_an_import_a_check_a_diff_or_the_comments()
  {
    // Act
    CommandLineOptions export = CommandLineOptions.Parse(["deck", "--export", "out.pptx", "--slides", "cover,3-4"]);
    CommandLineOptions import = CommandLineOptions.Parse(["--import", "deck.pptx", "out", "--slides", "2"]);
    CommandLineOptions check = CommandLineOptions.Parse(["deck", "--check", "--diff", "--slides", "2"]);
    CommandLineOptions diff = CommandLineOptions.Parse(["deck", "--diff", "main", "--slides", "2"]);
    CommandLineOptions comments = CommandLineOptions.Parse(["deck", "--comments", "--slides", "2"]);
    CommandLineOptions resolved = CommandLineOptions.Parse(["deck", "--comments", "--resolved", "--slides", "2"]);

    // Assert
    export.Slides.ShouldNotBeNull();
    import.Slides.ShouldNotBeNull();
    check.Slides.ShouldNotBeNull();
    diff.Slides.ShouldNotBeNull();
    comments.Slides.ShouldNotBeNull();
    resolved.Slides.ShouldNotBeNull();
  }

  [Theory]
  [InlineData("deck --list --slides 1")]
  [InlineData("deck --picks --resolved --slides 1")]
  [InlineData("deck --screenshot all --slides 1")]
  [InlineData("--import deck.pptx out --theme --slides 1")]
  public void Slides_combine_with_nothing_else(string arguments)
  {
    // Act
    Action parse = () => CommandLineOptions.Parse(arguments.Split(' '));

    // Assert
    parse.ShouldThrow<ArgumentException>().Message.ShouldContain("--slides");
  }

  [Fact]
  public void Diff_compares_against_head_unless_given_a_revision()
  {
    // Act
    CommandLineOptions head = CommandLineOptions.Parse(["deck", "--diff", "--json"]);
    CommandLineOptions range = CommandLineOptions.Parse(["deck", "--diff", "main..HEAD"]);

    // Assert
    head.Command.ShouldBe(HeadlessCommand.Diff);
    head.Revision.ShouldBe("HEAD");
    head.Json.ShouldBeTrue();
    range.Revision.ShouldBe("main..HEAD");
  }

  [Fact]
  public void Diff_against_a_deck_lists_its_changes_and_does_nothing_else()
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse(["deck", "--diff", "edited.pptx"]);
    Action check = () => CommandLineOptions.Parse(["deck", "--diff", "edited.pptx", "--check"]);

    // Assert
    options.Command.ShouldBe(HeadlessCommand.Diff);
    options.Revision.ShouldBe("edited.pptx");
    check.ShouldThrow<ArgumentException>().Message.ShouldContain(".pptx");
  }

  [Fact]
  public void Diff_narrows_a_check_and_pairs_a_screenshot_and_nothing_else()
  {
    // Act
    CommandLineOptions check = CommandLineOptions.Parse(["deck", "--diff", "main", "--check", "--json"]);
    CommandLineOptions screenshot = CommandLineOptions.Parse(["deck", "--screenshot", "cover", "--diff"]);
    ArgumentException list = Should.Throw<ArgumentException>(() =>
      CommandLineOptions.Parse(["deck", "--list", "--diff"]));

    // Assert
    check.Command.ShouldBe(HeadlessCommand.Check);
    check.Revision.ShouldBe("main");
    check.Json.ShouldBeTrue();
    screenshot.Command.ShouldBe(HeadlessCommand.Screenshot);
    screenshot.Revision.ShouldBe("HEAD");
    list.Message.ShouldBe("--diff combines only with --check and --screenshot.");
  }

  [Fact]
  public void Export_html_takes_the_file_it_writes()
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse(["deck", "--export-html", "deck.html"]);
    ArgumentException missing =
      Should.Throw<ArgumentException>(() => CommandLineOptions.Parse(["deck", "--export-html"]));

    // Assert
    options.Command.ShouldBe(HeadlessCommand.ExportHtml);
    options.Output.ShouldBe("deck.html");
    missing.Message.ShouldBe("--export-html requires 1 value(s).");
  }

  [Fact]
  public void Export_with_a_file_writes_the_deck_and_combines_with_nothing()
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse(["deck", "--export", "deck.pptx"]);
    ArgumentException error = Should.Throw<ArgumentException>(() =>
      CommandLineOptions.Parse(["deck", "--check", "--export", "deck.pptx"]));

    // Assert
    options.Command.ShouldBe(HeadlessCommand.ExportPptx);
    options.Output.ShouldBe("deck.pptx");
    options.Export.ShouldBeFalse();
    error.Message.ShouldStartWith("Use only one of");
  }

  [Fact]
  public void Export_adds_to_check_and_nothing_else()
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse(["deck", "--check", "--export"]);
    ArgumentException error = Should.Throw<ArgumentException>(() => CommandLineOptions.Parse(["deck", "--export"]));

    // Assert
    options.Export.ShouldBeTrue();
    error.Message.ShouldBe("--export requires --check.");
  }

  [Theory]
  [InlineData("--json")]
  [InlineData("--screenshot")]
  [InlineData("--screenshot cover --json")]
  [InlineData("--check --output out.png")]
  [InlineData("--export-html deck.html --output other.html")]
  [InlineData("--export deck.pptx --output other.pptx")]
  [InlineData("--check --port 5000")]
  [InlineData("--list --slide cover")]
  [InlineData("--element cover")]
  [InlineData("--docs fonts")]
  [InlineData("--docs charts waterfalls --json")]
  [InlineData("--list --port 5000")]
  [InlineData("deck --login")]
  [InlineData("--whoami --json")]
  [InlineData("--check --no-open")]
  [InlineData("--docs --no-open")]
  [InlineData("--login --no-open")]
  [InlineData("deck --list --all")]
  [InlineData("deck --comments --resolved --all")]
  [InlineData("deck --comments --last 5")]
  [InlineData("deck --picks --resolved --last 5")]
  [InlineData("deck --comments --resolved --last 0")]
  [InlineData("deck --comments --resolved --last abc")]
  public void Contradictory_or_incomplete_options_are_rejected(string arguments)
  {
    // Act
    Action parse = () => CommandLineOptions.Parse(arguments.Split(' '));

    // Assert
    parse.ShouldThrow<ArgumentException>();
  }

  [Theory]
  [InlineData("--login", AccountCommand.Login)]
  [InlineData("--logout", AccountCommand.Logout)]
  [InlineData("--whoami", AccountCommand.WhoAmI)]
  public void Account_commands_stand_alone(string argument, AccountCommand command)
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse([argument]);

    // Assert
    options.Account.ShouldBe(command);
    options.Command.ShouldBeNull();
  }

  [Fact]
  public void Every_documentation_topic_is_packaged()
  {
    // Arrange
    var topics = new List<string> { "" };
    topics.AddRange(Documentation.Topics);

    foreach (string topic in topics)
    {
      // Act
      var writer = new StringWriter();
      Documentation.Write(topic, writer);

      // Assert
      writer.ToString().ShouldStartWith(topic.Length == 0 ? "# Pintura" : $"# {topic}");
    }
  }

  [Fact]
  public void Docs_section_parses_and_prints_only_the_matching_section()
  {
    // Act
    CommandLineOptions options = CommandLineOptions.Parse(["--docs", "charts", "waterfalls"]);
    var writer = new StringWriter();
    Documentation.Write(options.Documentation!, writer, options.DocumentationSection);

    // Assert
    options.Documentation.ShouldBe("charts");
    options.DocumentationSection.ShouldBe("waterfalls");
    string output = writer.ToString();
    output.ShouldStartWith("## Waterfalls");
    output.ShouldNotContain("## Series");
    output.ShouldNotContain("## Data");
  }

  [Theory]
  [InlineData("tables", "table-styles", "## Table styles")]
  [InlineData("tables", "table_styles", "## Table styles")]
  [InlineData("tables", "styles", "## Table styles")]
  [InlineData("charts", "mistakes", "## Usual mistakes")]
  [InlineData("charts", "USUAL MISTAKES", "## Usual mistakes")]
  public void Docs_section_matches_by_slug_or_substring(string topic, string section, string expectedHeading)
  {
    // Act
    var writer = new StringWriter();
    Documentation.Write(topic, writer, section);

    // Assert
    writer.ToString().ShouldStartWith(expectedHeading);
  }

  [Fact]
  public void Every_documentation_section_prints_by_its_heading()
  {
    foreach (string topic in Documentation.Topics)
    {
      // Arrange
      var whole = new StringWriter();
      Documentation.Write(topic, whole);
      bool inFence = false;
      var headings = new List<string>();
      foreach (string line in whole.ToString().ReplaceLineEndings("\n").Split('\n'))
      {
        inFence ^= line.StartsWith("```", StringComparison.Ordinal);
        if (!inFence && line.StartsWith("## ", StringComparison.Ordinal))
        {
          headings.Add(line);
        }
      }

      foreach (string heading in headings)
      {
        // Act
        var writer = new StringWriter();
        Documentation.Write(topic, writer, heading[3..]);

        // Assert
        writer.ToString().ShouldStartWith(heading, customMessage: $"--docs {topic} {heading[3..]}");
      }
    }
  }

  [Fact]
  public void Docs_section_reports_available_or_ambiguous_sections()
  {
    // Act
    Action missing = () => Documentation.Write("charts", new StringWriter(), "nonexistent");
    Action ambiguous = () => Documentation.Write("charts", new StringWriter(), "s");

    // Assert
    missing.ShouldThrow<ArgumentException>().Message.ShouldBe(
      "Unknown section 'nonexistent' in 'charts'. Available: keys, series, waterfalls, data, example, usual-mistakes.");
    ambiguous.ShouldThrow<ArgumentException>().Message.ShouldBe(
      "Section 's' in 'charts' matches multiple sections: keys, series, waterfalls, usual-mistakes.");
  }

  [Fact]
  public void Discovery_finds_each_presentation_and_stops_at_it()
  {
    // Arrange
    using var folder = new TempFolder();
    folder.Write("a/presentation.yaml", "");
    folder.Write("a/nested/presentation.yaml", "");
    folder.Write("b/c/presentation.yaml", "");
    folder.Write("bin/d/presentation.yaml", "");

    // Act
    List<string> found = PresentationDiscovery.Find(folder.Root);

    // Assert
    found.ShouldBe([folder.PathTo("a"), folder.PathTo("b/c")]);
  }

  [Fact]
  public void List_prints_slides_under_their_sections()
  {
    // Arrange
    using var deck = new DeckFixture();
    var output = new StringWriter();

    // Act
    int exit = HeadlessRunner.Run(deck.Folder.PathTo("deck"), HeadlessCommand.List, null, null, false, output);

    // Assert
    exit.ShouldBe(0);
    output.ToString().ReplaceLineEndings("\n")
      .ShouldBe(" 1 one  cover    Hello\n   Results\n 2 two  content  Results in Results\n");
  }

  [Fact]
  public void List_exits_nonzero_when_a_slide_fails()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", "layout: content\ncolour: red");
    var output = new StringWriter();

    // Act
    int exit = HeadlessRunner.Run(deck.Folder.PathTo("deck"), HeadlessCommand.List, null, null, true, output);

    // Assert
    exit.ShouldBe(1);
    JsonDocument.Parse(output.ToString()).RootElement[1].GetProperty("error").GetString()!
      .ShouldStartWith("unknown key colour in ");
  }

  [Fact]
  public void Element_prints_each_property_beside_the_line_that_set_it()
  {
    // Arrange
    string root = Path.Combine(Repository.Root, "presentations", "example");
    var output = new StringWriter();

    // Act
    HeadlessRunner.Run(root, HeadlessCommand.Element, "revenue", "takeaway", false, output);

    // Assert
    string[] lines = output.ToString().ReplaceLineEndings("\n").Split('\n');
    lines.ShouldContain(line => line.Contains("fill") && line.Contains("accent1 lighter 80 (#") &&
      line.EndsWith("slides/revenue.yaml:12 elements.takeaway.fill"));
    lines.ShouldContain(line => line.Contains("size") &&
      line.EndsWith("themes/acme/styles.yaml:29 styles.callout.size"));
    lines.ShouldContain(line => line.Contains("run \"$11.4B\" .emphasis"));
  }

  [Fact]
  public void Element_json_is_compact_and_omits_inspector_only_fields()
  {
    // Arrange
    string root = Path.Combine(Repository.Root, "presentations", "example");
    var output = new StringWriter();

    // Act
    HeadlessRunner.Run(root, HeadlessCommand.Element, "revenue", "takeaway", true, output);

    // Assert
    string raw = output.ToString().TrimEnd('\r', '\n');
    raw.ShouldNotContain("\n");
    using JsonDocument doc = JsonDocument.Parse(raw);
    JsonElement rootElement = doc.RootElement;
    rootElement.TryGetProperty("source", out _).ShouldBeFalse();

    Dictionary<string, JsonElement> properties = rootElement.GetProperty("properties").EnumerateArray()
      .ToDictionary(property => property.GetProperty("key").GetString()!);
    foreach (JsonElement property in properties.Values)
    {
      property.TryGetProperty("source", out _).ShouldBeFalse();
      property.TryGetProperty("shown", out _).ShouldBeFalse();
    }
    properties["frame"].TryGetProperty("display", out _).ShouldBeFalse();
    properties["shape"].TryGetProperty("display", out _).ShouldBeFalse();
    properties["size"].TryGetProperty("display", out _).ShouldBeFalse();
    properties["fill"].GetProperty("display").GetString()!.ShouldStartWith("accent1 lighter 80 (#");
    properties["font"].GetProperty("display").GetString()!.ShouldStartWith("body (");

    JsonElement runProperty = rootElement.GetProperty("paragraphs")[1].GetProperty("runs")[1]
      .GetProperty("properties")[0];
    runProperty.TryGetProperty("source", out _).ShouldBeFalse();
    runProperty.TryGetProperty("shown", out _).ShouldBeFalse();

    // The HTTP inspector endpoint still receives full ElementDetail with Source and Shown.
    Presentation presentation = PresentationLoader.Load(root);
    Slide slide = HeadlessRunner.FindSlide(presentation, "revenue");
    SceneItem item = SceneBuilder.Build(presentation, slide).Items.Single(candidate => candidate.Id == "takeaway");
    ElementDetail inspector = HeadlessRunner.Detail(presentation.Theme, slide, item);
    inspector.Source.ShouldNotBeNull();
    inspector.Properties.Single(property => property.Key == "fill").Shown.ShouldNotBeNull();
    inspector.Properties.Single(property => property.Key == "fill").Source.ShouldNotBeNull();
  }

  [Fact]
  public void Element_text_caps_key_padding_at_32_characters()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("""
      type: line
      data: revenue.csv
      series:
        Space:
          points:
            "2024": { markers: { shape: diamond } }
      """);
    var output = new StringWriter();

    // Act
    HeadlessRunner.Run(deck.Folder.PathTo("deck"), HeadlessCommand.Element, "chart", "chart", false, output);

    // Assert
    string[] lines = output.ToString().ReplaceLineEndings("\n").Split('\n');
    string longKeyLine = lines.Single(line => line.Contains("series.Space.points.2024.markers.shape"));
    longKeyLine.ShouldContain("series.Space.points.2024.markers.shape  diamond");
    string shortKeyLine = lines.Single(line => line.TrimStart().StartsWith("type "));
    shortKeyLine.IndexOf("line", StringComparison.Ordinal).ShouldBe(2 + 32 + 2);
  }

  [Fact]
  public void Element_names_the_ids_on_the_slide_when_one_is_unknown()
  {
    // Arrange
    using var deck = new DeckFixture();

    // Act
    Action run = () => HeadlessRunner.Run(deck.Folder.PathTo("deck"), HeadlessCommand.Element, "two", "chart",
      false, new StringWriter());

    // Assert
    run.ShouldThrow<InvalidDataException>().Message
      .ShouldBe("No element 'chart' on slide 'two'. Available: page, title");
  }

  [Fact]
  public void A_slide_is_found_by_its_number_where_no_slide_has_that_id()
  {
    // Arrange
    using var deck = new DeckFixture();
    Presentation presentation = PresentationLoader.Load(deck.Folder.PathTo("deck"));

    // Act
    Slide slide = HeadlessRunner.FindSlide(presentation, "2");
    Action missing = () => HeadlessRunner.FindSlide(presentation, "3");

    // Assert
    slide.Id.ShouldBe("two");
    missing.ShouldThrow<InvalidDataException>().Message.ShouldBe("No slide '3'. Available: one, two, or 1-2");
  }


}