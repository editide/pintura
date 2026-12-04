using System.Text;
using Shouldly;
using Xunit;

namespace Pintura.Tests;

public class CheckTests
{
  private static BoxMeasure Box(string fit, double overflow, double? scale = null)
  {
    return new BoxMeasure("revenue", "takeaway", "slide", fit, 9, [4, 5], overflow, scale, null);
  }

  [Fact]
  public void Text_running_past_its_frame_is_an_error_naming_the_slide_and_element()
  {
    // Arrange
    var measurement = new Measurement([], [Box("none", 14)]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Level.ShouldBe("error");
    finding.Where.ShouldBe("revenue/takeaway");
    finding.Message.ShouldBe("text runs past its frame by 14pt, at 9 lines");
  }

  [Fact]
  public void An_element_the_theme_repeats_on_every_slide_is_reported_once()
  {
    // Arrange
    var measurement = new Measurement([],
    [
      new BoxMeasure("cover", "footer", "theme", "none", 1, [1], 3.8, null, null),
      new BoxMeasure("revenue", "footer", "theme", "none", 1, [1], 4.2, null, null),
      new BoxMeasure("capital", "footer", "theme", "none", 1, [1], 4.2, null, null)
    ]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("cover/footer");
    finding.Message.ShouldBe("text runs past its frame by up to 4.2pt, at 1 line, on 3 slides from the theme");
  }

  [Fact]
  public void Text_too_faint_against_what_it_sits_on_is_a_warning_naming_its_faintest()
  {
    // Arrange
    var measurement = new Measurement([], [], Contrasts:
    [
      new ContrastMeasure("cash", "sources", "slide", "$3.0B", "#FFFFFF", "#78E2B3", 10, false, "label"),
      new ContrastMeasure("cash", "sources", "slide", "$1.3B", "#FFFFFF", "#80DBF2", 10, false, "label"),
      new ContrastMeasure("cash", "sources", "slide", "$11.5B", "#FFFFFF", "#2AC27F", 10, false, "label"),
      new ContrastMeasure("cash", "units", "slide", "(in $ billions)", "#0A0F1F", "#FFFFFF", 10, false)
    ]);

    // Act
    List<Finding> findings = Checks.Contrast(measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Level.ShouldBe("warning");
    finding.Where.ShouldBe("cash/sources");
    finding.Message.ShouldBe("its data label \"$1.3B\", #FFFFFF on #80DBF2, has a contrast of 1.6:1, below 1.8:1, " +
      "and 1 more like it");
  }

  [Fact]
  public void White_on_a_bright_accent_professional_decks_use_is_contrast_enough()
  {
    // Arrange
    var measurement = new Measurement([], [], Contrasts:
    [
      new ContrastMeasure("cash", "uses", "slide", "$14.1B", "#FFFFFF", "#20B3D8", 10, false, "label"),
      new ContrastMeasure("business", "band", "slide", "Data centers", "#FFFFFF", "#ED7D31", 11, true)
    ]);

    // Act
    List<Finding> findings = Checks.Contrast(measurement);

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Contrast_runs_from_one_for_the_same_luminance_to_twenty_one_for_black_on_white()
  {
    // Arrange
    (string white, string black) = ("#FFFFFF", "#000000");

    // Act
    double most = ColorMath.Contrast(black, white);
    double none = ColorMath.Contrast(white, white);

    // Assert
    most.ShouldBe(21, 1e-9);
    none.ShouldBe(1, 1e-9);
  }

  [Fact]
  public void Subpixel_overflow_is_rounding_rather_than_a_finding()
  {
    // Arrange
    var measurement = new Measurement([], [Box("none", 0.4)]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Text_that_would_wrap_past_its_frame_set_a_hair_wider_is_a_warning()
  {
    // Arrange
    var measurement = new Measurement([], [Box("none", 0) with { Lines = 1, Paragraphs = [1], Tight = 5.4 }]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Level.ShouldBe("warning");
    finding.Where.ShouldBe("revenue/takeaway");
    finding.Message.ShouldBe("text barely fits its frame's width: set 1% wider, as another browser or PowerPoint " +
      "may, it wraps 5.4pt past the frame");
  }

  [Fact]
  public void Text_with_room_to_spare_across_is_not_tight()
  {
    // Arrange
    var measurement = new Measurement([], [Box("none", 0) with { Tight = 0.3 }]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void A_paragraph_wrapping_onto_a_line_of_one_or_two_words_is_a_warning_quoting_it()
  {
    // Arrange
    var measurement = new Measurement([], [Box("none", 0) with { Runts = [new Runt(1, "by Europe")] }]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Level.ShouldBe("warning");
    finding.Where.ShouldBe("revenue/takeaway");
    finding.Message.ShouldBe("paragraph 2 wraps onto a last line of two words, \"by Europe\"");
  }

  [Fact]
  public void A_box_of_one_paragraph_wrapping_onto_one_word_names_no_paragraph()
  {
    // Arrange
    var measurement = new Measurement([],
      [Box("none", 0) with { Paragraphs = [2], Runts = [new Runt(0, "Europe")] }]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    findings.ShouldHaveSingleItem().Message.ShouldBe("text wraps onto a last line of one word, \"Europe\"");
  }

  [Fact]
  public void A_table_cell_wrapping_onto_one_word_names_its_row_and_column()
  {
    // Arrange
    var measurement = new Measurement([], [Box("none", 0) with
    {
      Kind = "table",
      Paragraphs = [1, 2, 1],
      Runts = [new Runt(0, "Europe", 3, 2), new Runt(1, "total", 4, 1)]
    }]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    findings.ShouldHaveSingleItem().Message.ShouldBe("the cell at row 3, column 2 wraps onto a last line of one " +
      "word, \"Europe\"; paragraph 2 of the cell at row 4, column 1 wraps onto a last line of one word, \"total\"");
  }

  [Fact]
  public void Shrunk_text_that_still_overflows_names_its_scale()
  {
    // Arrange
    var measurement = new Measurement([], [Box("shrink", 3.5, 0.25)]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    findings.ShouldHaveSingleItem().Message.ShouldBe("text overflows its box by 3.5pt even shrunk to 25%");
  }

  [Fact]
  public void A_missing_font_on_wsl_names_the_fontconfig_fix()
  {
    // Arrange
    var measurement = new Measurement([new FontMeasure("Georgia", false), new FontMeasure("Arial", true)], []);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(true, false));

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Level.ShouldBe("warning");
    finding.Where.ShouldBe("font Georgia");
    finding.Message.ShouldContain("<dir>/mnt/c/Windows/Fonts</dir>");
    finding.Message.ShouldContain("/etc/fonts/local.conf");
  }

  [Fact]
  public void A_font_missing_even_from_the_windows_fonts_has_no_fix_to_name()
  {
    // Arrange
    var measurement = new Measurement([new FontMeasure("Brand Sans", false)], []);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(true, true));

    // Assert
    findings.ShouldHaveSingleItem().Message.ShouldNotContain("local.conf");
  }

  [Fact]
  public void Text_shrunk_below_the_themes_threshold_is_a_warning()
  {
    // Arrange
    var measurement = new Measurement([], [Box("shrink", 0, 0.55)]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false), 70);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Level.ShouldBe("warning");
    finding.Message.ShouldBe("text shrunk to 55%, below the theme's 70%");
  }

  [Fact]
  public void Without_a_threshold_in_the_theme_shrinking_is_never_a_finding()
  {
    // Arrange
    var measurement = new Measurement([], [Box("shrink", 0, 0.2)]);

    // Act
    List<Finding> findings = Checks.Text(measurement, new FontSetting(false, false));

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Each_seeded_fault_yields_its_finding_and_nothing_else()
  {
    // Arrange
    string repository = Repository.Root;
    Presentation presentation = PresentationLoader.Load(Path.Combine(repository, "src", "Pintura.Tests", "fixtures",
      "faults"), repository);

    // Act
    List<Finding> findings = Checks.Structure(presentation);
    findings.AddRange(Checks.Geometry(presentation));
    findings.AddRange(Checks.Consistency(presentation));
    findings.AddRange(Checks.Export(presentation));

    // Assert
    findings.Select(finding => $"{finding.Level} {finding.Kind} {finding.Where}").ShouldBe([
      "error structure broken",
      "warning geometry off-slide/badge",
      "warning geometry overlap/second",
      "warning geometry near-miss/body",
      "warning geometry uneven-row/box",
      "error geometry wide-table/table",
      "warning consistency moved-title/title",
      "warning consistency small-body/body",
      "warning consistency off-slide/note",
      "warning export off-slide/pointer"
    ]);
    Finding broken = findings[0];
    (broken.File, broken.Line, broken.Topic).ShouldBe(("src/Pintura.Tests/fixtures/faults/slides/broken.yaml", 6,
      "styles"));
  }

  [Fact]
  public void The_same_fill_and_opacity_on_several_slides_want_a_style()
  {
    // Arrange
    using var deck = new DeckFixture();
    foreach (string slide in new[] { "a", "b", "c" })
    {
      deck.Write($"deck/slides/{slide}.yaml", """
        layout: content
        elements:
          - id: credit
            shape: rectangle
            frame: [620, 442, 300, 24]
            fill: dark1
            opacity: 55
            text: Credit
        """);
    }
    deck.Write("deck/presentation.yaml", "name: Test deck\ntheme: ../theme\nslides: [a, b, c]");

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.Select(finding => finding.Message).ShouldContain(
      "the same one-off formatting (fill: dark1, opacity: 55) is on 3 slides, a, b, c; name a style for it in " +
      "styles.yaml");
  }

  [Fact]
  public void The_same_fill_and_stroke_on_several_shapes_of_one_slide_want_a_style()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/a.yaml", """
      layout: content
      elements:
        - { id: dot_1, shape: ellipse, frame: [100, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: "1" }
        - { id: dot_2, shape: ellipse, frame: [200, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: "2" }
        - { id: dot_3, shape: ellipse, frame: [300, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: "3" }
      """);
    deck.Write("deck/presentation.yaml", "name: Test deck\ntheme: ../theme\nslides: [a]");

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.Select(finding => (finding.Where, finding.Message)).ShouldContain(("a/dot_1",
      "the same one-off formatting (bold: true, fill: accent1, stroke: none) is on 3 elements of a (dot_1, dot_2, " +
      "dot_3); name a style for it in styles.yaml"));
  }

  [Fact]
  public void The_same_formatting_on_two_shapes_of_one_slide_is_still_a_one_off()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/a.yaml", """
      layout: content
      elements:
        - { id: dot_1, shape: ellipse, frame: [100, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: "1" }
        - { id: dot_2, shape: ellipse, frame: [200, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: "2" }
      """);
    deck.Write("deck/presentation.yaml", "name: Test deck\ntheme: ../theme\nslides: [a]");

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.ShouldNotContain(finding => finding.Message.Contains("one-off formatting"));
  }

  [Fact]
  public void The_same_fill_on_boxes_of_different_styles_is_a_coincidence_rather_than_a_style()
  {
    // Arrange
    using var deck = new DeckFixture();
    foreach ((string slide, string style) in new[] { ("a", "lead"), ("b", "caption"), ("c", "callout") })
    {
      deck.Write($"deck/slides/{slide}.yaml", $"""
        layout: content
        elements:
          - id: box
            shape: rectangle
            frame: left
            style: {style}
            fill: dark1
        """);
    }
    deck.Write("deck/presentation.yaml", "name: Test deck\ntheme: ../theme\nslides: [a, b, c]");

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.ShouldNotContain(finding => finding.Message.Contains("one-off formatting"));
  }

  [Fact]
  public void Alignment_only_overrides_are_not_flagged_as_repeated_one_offs()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/a.yaml", """
      layout: content
      elements:
        - { id: r1, text: "100", align: right, frame: [60, 100, 80, 20] }
        - { id: r2, text: "200", align: right, frame: [60, 130, 80, 20] }
        - { id: r3, text: "300", align: right, frame: [60, 160, 80, 20] }
        - { id: v1, text: "A", valign: bottom, frame: [180, 100, 80, 20] }
        - { id: v2, text: "B", valign: bottom, frame: [180, 130, 80, 20] }
        - { id: v3, text: "C", valign: bottom, frame: [180, 160, 80, 20] }
        - { id: b1, text: "X", align: center, valign: top, frame: [300, 100, 80, 20] }
        - { id: b2, text: "Y", align: center, valign: top, frame: [300, 130, 80, 20] }
        - { id: b3, text: "Z", align: center, valign: top, frame: [300, 160, 80, 20] }
      """);
    deck.Write("deck/presentation.yaml", "name: Test deck\ntheme: ../theme\nslides: [a]");

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.ShouldNotContain(finding => finding.Message.Contains("one-off formatting"));
  }

  [Fact]
  public void Styling_one_offs_with_or_without_alignment_are_still_flagged()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/a.yaml", """
      layout: content
      elements:
        - { id: p1, text: "P1", size: 10, insets: [7, 0, 0, 0], frame: [60, 100, 80, 20] }
        - { id: p2, text: "P2", size: 10, insets: [7, 0, 0, 0], frame: [160, 100, 80, 20] }
        - { id: p3, text: "P3", size: 10, insets: [7, 0, 0, 0], frame: [260, 100, 80, 20] }
        - { id: c1, text: "C1", color: dark1, align: left, frame: [60, 160, 80, 20] }
        - { id: c2, text: "C2", color: dark1, align: left, frame: [160, 160, 80, 20] }
        - { id: c3, text: "C3", color: dark1, align: left, frame: [260, 160, 80, 20] }
        - { id: b1, shape: rectangle, fill: light1, stroke: { color: accent1, width: 1 }, frame: [60, 220, 80, 40] }
        - { id: b2, shape: rectangle, fill: light1, stroke: { color: accent1, width: 1 }, frame: [160, 220, 80, 40] }
        - { id: b3, shape: rectangle, fill: light1, stroke: { color: accent1, width: 1 }, frame: [260, 220, 80, 40] }
      """);
    deck.Write("deck/presentation.yaml", "name: Test deck\ntheme: ../theme\nslides: [a]");

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.Select(finding => finding.Message).ShouldContain(
      "the same one-off formatting (size: 10, insets: [7, 0, 0, 0]) is on 3 elements of a (p1, p2, p3); name a " +
      "style for it in styles.yaml");
    findings.Select(finding => finding.Message).ShouldContain(
      "the same one-off formatting (color: dark1, align: left) is on 3 elements of a (c1, c2, c3); name a style " +
      "for it in styles.yaml");
    findings.Select(finding => finding.Message).ShouldContain(
      "the same one-off formatting (fill: light1, stroke.color: accent1, stroke.width: 1) is on 3 elements of a " +
      "(b1, b2, b3); name a style for it in styles.yaml");
  }

  [Fact]
  public void A_slide_size_of_its_own_exports_as_it_is()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/presentation.yaml", """
      name: Test deck
      theme: ../theme
      size: [1088, 612]
      slides: [one, two]
      """);

    // Act
    List<Finding> findings = Checks.Export(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Every_presentation_comes_back_clean()
  {
    // Arrange
    string repository = Repository.Root;
    string[] roots = [.. Directory.GetDirectories(Path.Combine(repository, "presentations")),
      Path.Combine(repository, "src", "Pintura.Tests", "fixtures", "charts")];

    foreach (string root in roots)
    {
      // Act
      Presentation presentation = PresentationLoader.Load(root);
      List<Finding> findings = Checks.Structure(presentation);
      findings.AddRange(Checks.Geometry(presentation));
      findings.AddRange(Checks.Consistency(presentation));

      // Assert
      findings.ShouldBeEmpty(Path.GetFileName(root));
    }
  }

  [Fact]
  public void A_title_in_a_style_of_its_own_is_not_measured_against_the_other_titles()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("theme/layouts/cover.yaml", """
      name: Cover
      title: { frame: [60, 190, 840, 90], style: display }
      """);
    deck.Write("deck/slides/one.yaml", "layout: cover\ntitle: Hello");
    foreach (string id in new[] { "two", "three", "four" })
    {
      deck.Write($"deck/slides/{id}.yaml", "layout: content\ntitle: Results");
    }
    deck.Write("deck/presentation.yaml", """
      name: Test deck
      theme: ../theme
      slides: [one, two, three, four]
      """);
    string styles = DeckFixture.Styles.Replace("  title: { font: heading, size: 28 }",
      "  title: { font: heading, size: 28 }\n  display: { font: heading, size: 40 }");
    deck.Write("theme/styles.yaml", styles);

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void A_title_sized_by_its_layout_is_not_measured_against_the_other_titles()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("theme/layouts/cover.yaml", """
      name: Cover
      title: { frame: [60, 190, 840, 90], size: 48 }
      """);
    deck.Write("deck/slides/one.yaml", "layout: cover\ntitle: Hello");
    foreach (string id in new[] { "two", "three", "four" })
    {
      deck.Write($"deck/slides/{id}.yaml", "layout: content\ntitle: Results");
    }
    deck.Write("deck/presentation.yaml", """
      name: Test deck
      theme: ../theme
      slides: [one, two, three, four]
      """);

    // Act
    List<Finding> findings = Checks.Consistency(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void A_box_inside_another_is_layering_rather_than_an_overlap()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: card
          shape: rectangle
          frame: [100, 200, 300, 200]
        - id: label
          text: Inside the card
          frame: [120, 220, 200, 40]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Interlocking_home_plate_and_chevrons_do_not_report_an_overlap()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: phase_0
          shape: home_plate
          adjust: { point: 9 }
          frame: [100, 200, 60, 46]
        - id: phase_1
          shape: chevron
          adjust: { point: 9 }
          frame: [158, 200, 60, 46]
        - id: phase_2
          shape: chevron
          adjust: { point: 9 }
          frame: [216, 200, 60, 46]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("overlaps")).ToList();

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Overlapping_chevrons_are_still_reported()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: phase_0
          shape: home_plate
          adjust: { point: 9 }
          frame: [100, 200, 60, 46]
        - id: phase_1
          shape: chevron
          adjust: { point: 9 }
          frame: [148, 200, 60, 46]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("overlaps")).ToList();

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/phase_1");
    finding.Message.ShouldStartWith("overlaps phase_0");
  }

  [Fact]
  public void Non_rectangular_shapes_test_their_drawn_geometry_for_overlaps()
  {
    // Arrange: each pair's bounding boxes overlap, yet only the colliding pair's polygons intersect.
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: diamond
          shape: diamond
          frame: [60, 120, 80, 80]
        - id: corner_clear
          shape: rectangle
          frame: [120, 120, 40, 20]
        - id: ellipse
          shape: ellipse
          frame: [200, 120, 100, 100]
        - id: outside_arc
          shape: rectangle
          frame: [288, 120, 40, 12]
        - id: para_a
          shape: parallelogram
          adjust: { slant: 20 }
          frame: [360, 120, 80, 60]
        - id: para_b
          shape: parallelogram
          adjust: { slant: 20 }
          frame: [425, 120, 80, 60]
        - id: arrow
          shape: arrow
          adjust: { point: 20 }
          frame: [60, 260, 100, 60]
        - id: beside_shaft
          shape: rectangle
          frame: [60, 260, 60, 12]
        - id: triangle
          shape: triangle
          direction: up
          frame: [240, 260, 80, 80]
        - id: hits_triangle
          shape: rectangle
          frame: [295, 290, 40, 40]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("overlaps")).ToList();

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/hits_triangle");
    finding.Message.ShouldStartWith("overlaps triangle");
  }

  [Fact]
  public void A_line_running_through_a_box_between_the_two_it_joins_is_reported_on_the_line()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: first
          shape: rectangle
          frame: [100, 200, 100, 50]
        - id: middle
          shape: rectangle
          frame: [270, 210, 60, 50]
        - id: last
          shape: rectangle
          frame: [400, 200, 100, 50]
        - id: link
          line: { from: [200, 225], to: [400, 225] }
          end: triangle
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    Finding finding = findings.Where(finding => finding.Message.StartsWith("runs through")).ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/link");
    finding.Message.ShouldBe("runs through middle");
  }

  [Fact]
  public void An_arc_running_through_a_box_is_reported_but_not_one_ending_inside_a_box_it_points_into()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: start
          shape: rectangle
          frame: [70, 280, 60, 40]
        - id: crossed
          shape: rectangle
          frame: [220, 185, 60, 40]
        - id: loop
          arc: { from: 180, to: 359 }
          frame: [100, 200, 300, 200]
          end: triangle
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.Where(finding => finding.Message.StartsWith("runs through")).Select(finding => finding.Message)
      .ShouldBe(["runs through crossed"]);
  }

  [Fact]
  public void A_line_crossing_a_text_box_with_nothing_drawn_around_it_counts_only_where_its_text_is()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: note
          text: A short note
          frame: [200, 200, 300, 100]
        - id: under
          line: { from: [150, 280], to: [550, 280] }
        - id: through
          line: { from: [150, 210], to: [550, 210] }
      """);
    var measurement = new Measurement([],
      [new BoxMeasure("two", "note", "slide", "none", 1, [1], 0, null, null, Ink: [[200, 200, 120, 20]])]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.Where(finding => finding.Message.StartsWith("runs through")).ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/through");
    finding.Message.ShouldBe("runs through note's text");
  }

  [Fact]
  public void Facing_edges_a_few_points_apart_are_spacing_rather_than_a_near_miss()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: body
          text: Body
          frame: content
        - id: source
          text: Source
          frame: [40, 482, 600, 20]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void An_item_layered_inside_another_is_not_a_near_miss_for_items_outside_it()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: panel
          shape: rectangle
          frame: [40, 120, 500, 320]
        - id: highlight
          shape: rectangle
          frame: [480, 292, 40, 130]
        - id: side_head
          text: Beside the panel
          frame: [560, 290, 300, 18]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Items_layered_inside_the_same_one_are_still_near_misses_for_each_other()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: panel
          shape: rectangle
          frame: [40, 120, 500, 320]
        - id: first
          text: First
          frame: [60, 140, 200, 40]
        - id: second
          text: Second
          frame: [280, 142, 200, 40]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.Select(finding => finding.Where).ShouldBe(["two/second"]);
  }

  [Fact]
  public void Items_sharing_a_centre_line_are_aligned_rather_than_near_misses()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: label
          text: Label
          frame: [60, 140, 100, 20]
        - id: icon
          shape: ellipse
          frame: [170, 142, 16, 16]
        - id: off_centre
          shape: ellipse
          frame: [200, 141, 16, 16]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.Select(finding => finding.Where).ShouldBe(["two/off_centre"]);
  }

  [Fact]
  public void Text_edges_its_alignment_leaves_ragged_are_not_near_misses()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: head
          text: A centred head
          align: center
          valign: middle
          frame: [50, 140, 240, 20]
        - id: badge
          shape: ellipse
          frame: [52, 170, 30, 30]
        - id: label
          text: Left-aligned label
          frame: [400, 140, 238, 40]
        - id: note
          text: Another left-aligned note
          frame: [400, 200, 240, 42]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Text_edges_its_alignment_anchors_are_still_near_misses()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: badge
          shape: ellipse
          frame: [400, 100, 30, 30]
        - id: label
          text: Left-aligned label
          frame: [402, 140, 238, 40]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/label");
    finding.Message.ShouldBe("left edge at x 402 is 2pt from badge's left edge at x 400");
  }

  [Fact]
  public void Text_in_a_box_it_draws_keeps_every_edge()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: badge
          shape: ellipse
          frame: [52, 100, 30, 30]
        - id: band
          text: A filled band
          align: center
          fill: light2
          frame: [50, 140, 240, 20]
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.Select(finding => finding.Where).ShouldBe(["two/band"]);
  }

  [Fact]
  public void A_straight_lines_run_is_compared_only_with_other_lines()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: box
          shape: rectangle
          frame: [365, 256, 200, 60]
        - id: arrow
          line: { from: [300, 254], to: [365, 254] }
        - id: label
          shape: rectangle
          text: Beside the arrow
          frame: [600, 140, 120, 20]
        - id: other_arrow
          line: { from: [600, 162], to: [700, 162] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void A_straight_line_ending_short_of_a_box_or_off_another_line_is_a_near_miss()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: box
          shape: rectangle
          frame: [400, 300, 200, 60]
        - id: down
          line: { from: [500, 200], to: [500, 298] }
        - id: across
          line: { from: [100, 150], to: [300, 150] }
        - id: below
          line: { from: [320, 152], to: [380, 152] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.Select(finding => $"{finding.Where}: {finding.Message}").ShouldBe([
      "two/down: end at y 298 is 2pt from box's top edge at y 300",
      "two/below: start at y 152 is 2pt from across's start at y 150; end at y 152 is 2pt from across's start at y 150"
    ]);
  }

  [Fact]
  public void A_contained_picture_is_placed_where_its_image_draws_rather_than_by_its_frame()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/media/logo.svg", """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 176 41"/>""");
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: logo
          picture: ../media/logo.svg
          frame: [371.5, 224, 217, 41]
        - id: framed
          shape: rectangle
          frame: [373, 300, 140, 30]
        - id: drawn
          shape: rectangle
          frame: [390, 360, 100, 30]
      """);
    var measurement = new Measurement([], [], Pictures: [new PictureMeasure("two", "logo", "slide", [392, 224, 176, 41])]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/drawn");
    finding.Message.ShouldBe("left edge at x 390 is 2pt from logo's left edge at x 392");
  }

  [Fact]
  public void Unused_theme_areas_are_ignored_while_layout_and_used_areas_remain_near_misses()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("theme/layouts/custom.yaml", """
      name: Custom
      areas:
        band: [100, 200, 500, 100]
      """);
    deck.Write("deck/slides/two.yaml", """
      layout: content
      elements:
        - id: card
          shape: rectangle
          frame: [200, 102, 268, 40]
      """);

    // Act
    List<Finding> unused = Checks.Geometry(deck.Load());

    deck.Write("deck/slides/two.yaml", """
      layout: content
      elements:
        - id: used
          shape: rectangle
          frame: left
        - id: card
          shape: rectangle
          frame: [500, 102, 200, 40]
      """);
    List<Finding> referenced = Checks.Geometry(deck.Load());

    deck.Write("deck/slides/two.yaml", """
      layout: custom
      elements:
        - id: card
          shape: rectangle
          frame: [102, 220, 200, 40]
      """);
    List<Finding> layoutArea = Checks.Geometry(deck.Load());

    // Assert
    unused.ShouldBeEmpty();
    referenced.ShouldContain(finding => finding.Where == "two/card" &&
      finding.Message == "top edge at y 102 is 2pt from the left area's top edge at y 100");
    layoutArea.ShouldContain(finding => finding.Where == "two/card" &&
      finding.Message == "left edge at x 102 is 2pt from the band area's left edge at x 100");
  }

  [Fact]
  public void Regular_vertical_stack_checks_only_outer_bounds_against_another_column()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      elements:
        - id: matrix
          shape: rectangle
          frame: [56, 107, 540, 317]
        - id: k1
          shape: ellipse
          frame: [620, 369, 15, 15]
        - id: k2
          shape: ellipse
          frame: [620, 388, 15, 15]
        - id: k3
          shape: ellipse
          frame: [620, 407, 15, 15]
        - id: k4
          shape: ellipse
          frame: [620, 426, 15, 15]
        - id: k5
          shape: ellipse
          frame: [620, 445, 15, 15]
      """);

    // Act
    List<Finding> matrixFirst = Checks.Geometry(deck.Load());

    deck.Write("deck/slides/two.yaml", """
      layout: content
      elements:
        - id: k1
          shape: ellipse
          frame: [620, 369, 15, 15]
        - id: k2
          shape: ellipse
          frame: [620, 388, 15, 15]
        - id: k3
          shape: ellipse
          frame: [620, 407, 15, 15]
        - id: k4
          shape: ellipse
          frame: [620, 426, 15, 15]
        - id: k5
          shape: ellipse
          frame: [620, 445, 15, 15]
        - id: matrix
          shape: rectangle
          frame: [56, 107, 540, 317]
      """);
    List<Finding> stackFirst = Checks.Geometry(deck.Load());

    deck.Write("deck/slides/two.yaml", """
      layout: content
      elements:
        - id: matrix
          shape: rectangle
          frame: [56, 107, 540, 355]
        - id: k1
          shape: ellipse
          frame: [620, 109, 15, 15]
        - id: k2
          shape: ellipse
          frame: [620, 128, 15, 15]
        - id: k3
          shape: ellipse
          frame: [620, 147, 15, 15]
      """);
    List<Finding> outerBound = Checks.Geometry(deck.Load());

    // Assert
    matrixFirst.ShouldBeEmpty();
    stackFirst.ShouldBeEmpty();
    Finding finding = outerBound.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/k1");
    finding.Message.ShouldBe("top edge at y 109 is 2pt from matrix's top edge at y 107");
  }

  [Fact]
  public void Regular_horizontal_stack_checks_only_outer_bounds()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      elements:
        - id: note
          shape: rectangle
          frame: [120, 200, 144, 40]
        - id: s1
          shape: rectangle
          frame: [100, 112, 80, 40]
        - id: s2
          shape: rectangle
          frame: [182, 112, 80, 40]
        - id: s3
          shape: rectangle
          frame: [264, 112, 80, 40]
        - id: s4
          shape: rectangle
          frame: [346, 112, 80, 40]
      """);

    // Act
    List<Finding> interiorOnly = Checks.Geometry(deck.Load());

    deck.Write("deck/slides/two.yaml", """
      layout: content
      elements:
        - id: note
          shape: rectangle
          frame: [98, 200, 140, 40]
        - id: s1
          shape: rectangle
          frame: [100, 112, 80, 40]
        - id: s2
          shape: rectangle
          frame: [182, 112, 80, 40]
        - id: s3
          shape: rectangle
          frame: [264, 112, 80, 40]
      """);
    List<Finding> outerBound = Checks.Geometry(deck.Load());

    // Assert
    interiorOnly.ShouldBeEmpty();
    Finding finding = outerBound.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/s1");
    finding.Message.ShouldBe("left edge at x 100 is 2pt from note's left edge at x 98");
  }

  [Fact]
  public void A_picture_whose_image_has_empty_margins_built_in_wants_trimming()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/media/logo.svg", """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 40"/>""");
    deck.Write("deck/media/icon.svg", """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>""");
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: logo
          picture: ../media/logo.svg
          frame: [40, 100, 100, 40]
        - id: icon
          picture: ../media/icon.svg
          fill: accent1
          frame: [40, 200, 24, 24]
      """);
    var measurement = new Measurement([], [], Pictures:
    [
      new PictureMeasure("two", "logo", "slide", [40, 100, 100, 40], [0.037, 0.193, 0.038, 0.253]),
      new PictureMeasure("two", "icon", "slide", [40, 200, 24, 24], [0.1, 0.1, 0.1, 0.1])
    ]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/logo");
    finding.Message.ShouldBe("../media/logo.svg has empty margins built in, 19% of its height at the top and 25% at " +
      "the bottom, so its frame doesn't meet what it draws; trim the file");
  }

  [Fact]
  public void Text_inside_a_charts_frame_is_reported_where_its_lines_cross_the_charts_labels()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("type: clustered_column\ndata: revenue.csv");
    deck.Write("deck/slides/chart.yaml", """
      layout: content
      title: Results
      elements:
        - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }
        - { id: note, text: A note, frame: [60, 360, 300, 40] }
        - { id: aside, text: Clear of the labels, frame: [400, 110, 200, 40] }
      """);
    var measurement = new Measurement([],
    [
      new BoxMeasure("chart", "note", "slide", "none", 1, [1], 0, null, null, Ink: [[62, 372, 80, 14]]),
      new BoxMeasure("chart", "aside", "slide", "none", 1, [1], 0, null, null, Ink: [[402, 112, 120, 14]])
    ],
    [
      new ChartMeasure("chart", "chart", [new ChartLabel("2024", [120, 380, 30, 12]),
        new ChartLabel("2025", [300, 380, 30, 12]), new ChartLabel("4,086", [430, 140, 36, 12])])
    ]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("chart/note");
    finding.Message.ShouldBe("its text crosses chart's label 2024");
  }

  [Fact]
  public void Data_labels_with_no_room_past_the_plots_edge_are_reported_with_how_to_make_room()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("type: clustered_column\ndata: revenue.csv");
    deck.Write("deck/slides/chart.yaml", """
      layout: content
      title: Results
      elements:
        - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }
      """);
    var measurement = new Measurement([], [],
    [
      new ChartMeasure("chart", "chart", [new ChartLabel("2024", [120, 380, 30, 12]),
        new ChartLabel("$8.5B", [430, 110, 36, 12], Moved: "top"),
        new ChartLabel("$8.0B", [500, 110, 36, 12], Moved: "top"),
        new ChartLabel("($1.2B)", [300, 360, 36, 12], Moved: "bottom")])
    ]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    findings.Select(finding => $"{finding.Where} {finding.Message}").ShouldBe(
    [
      "chart/chart its data labels $8.5B and $8.0B have no room past its top edge, so they're drawn over " +
        "their data; raise its value axis's max",
      "chart/chart its data label ($1.2B) has no room past its bottom edge, so it's drawn over its data; " +
        "lower its value axis's min"
    ], ignoreOrder: true);
  }

  [Fact]
  public void A_data_label_drawn_over_its_charts_category_labels_is_reported()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("type: clustered_column\ndata: revenue.csv");
    deck.Write("deck/slides/chart.yaml", """
      layout: content
      title: Results
      elements:
        - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }
      """);
    var measurement = new Measurement([], [],
    [
      new ChartMeasure("chart", "chart", [new ChartLabel("2024", [120, 380, 30, 12], Part: "category_axis"),
        new ChartLabel("2025", [300, 380, 30, 12], Part: "category_axis"),
        new ChartLabel("($49M)", [296, 374, 38, 12], Part: "label"),
        new ChartLabel("$2.6B", [120, 200, 36, 12], Part: "label")])
    ]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("chart/chart");
    finding.Message.ShouldBe("its data label ($49M) crosses its category label 2025; lower its value axis's min");
  }

  [Fact]
  public void Axis_labels_touching_text_or_the_other_axiss_labels_are_squeezed()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("type: line\ndata: revenue.csv");
    deck.Write("deck/slides/chart.yaml", """
      layout: content
      title: Results
      elements:
        - { id: chart, chart: revenue, frame: [40, 120, 600, 280] }
        - { id: units, text: (in %), frame: [40, 100, 150, 16] }
      """);
    var measurement = new Measurement([],
      [new BoxMeasure("chart", "units", "slide", "none", 1, [1], 0, null, null, Ink: [[40, 101, 40, 14]])],
    [
      new ChartMeasure("chart", "chart", [new ChartLabel("10%", [44, 116.6, 20, 12], Part: "value_axis"),
        new ChartLabel("(40%)", [40, 378, 28, 12], Part: "value_axis"),
        new ChartLabel("Sep 30", [60, 388, 30, 12], Part: "category_axis"),
        new ChartLabel("Oct 3", [120, 388, 30, 12], Part: "category_axis")])
    ]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("chart/chart");
    finding.Message.ShouldBe("its axis labels are squeezed: (40%) crosses Sep 30; 10% is 1.6pt from units's text; " +
      "leave 3pt around them");
  }

  [Fact]
  public void Axis_labels_with_room_around_them_are_not_squeezed()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("type: line\ndata: revenue.csv");
    deck.Write("deck/slides/chart.yaml", """
      layout: content
      title: Results
      elements:
        - { id: chart, chart: revenue, frame: [40, 120, 600, 280] }
        - { id: units, text: (in %), frame: [40, 100, 150, 16] }
      """);
    var measurement = new Measurement([],
      [new BoxMeasure("chart", "units", "slide", "none", 1, [1], 0, null, null, Ink: [[40, 101, 40, 14]])],
    [
      new ChartMeasure("chart", "chart", [new ChartLabel("10%", [44, 124, 20, 12], Part: "value_axis"),
        new ChartLabel("(40%)", [40, 370, 28, 12], Part: "value_axis"),
        new ChartLabel("10%", [70, 340, 20, 12], Part: "label"),
        new ChartLabel("Sep 30", [60, 388, 30, 12], Part: "category_axis")])
    ]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void An_axis_label_the_plot_narrowed_for_is_an_export_warning_since_PowerPoint_cuts_it_off()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("type: line\ndata: revenue.csv");
    deck.Write("deck/slides/chart.yaml", """
      layout: content
      title: Results
      elements:
        - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }
      """);
    var measurement = new Measurement([], [],
    [
      new ChartMeasure("chart", "chart", [new ChartLabel("2024", [40, 380, 30, 12], Clipped: true),
        new ChartLabel("2025", [300, 380, 30, 12]), new ChartLabel("2026", [600, 380, 30, 12], Clipped: true)])
    ]);

    // Act
    List<Finding> findings = Checks.Export(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("chart/chart");
    finding.Message.ShouldBe(
      "PowerPoint can't narrow a chart's plot to fit its axis labels 2024 and 2026, so it cuts them off at its edge");
  }

  [Fact]
  public void A_charts_plot_insets_are_an_export_warning()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("type: line\ndata: revenue.csv\nplot: { insets: [0, 20, 0, 0] }");

    // Act
    List<Finding> findings = Checks.Export(deck.Load());

    // Assert
    findings.Select(finding => $"{finding.Where} {finding.Message}").ShouldContain(
      "chart/chart a chart's plot insets aren't exported, so PowerPoint places its plot itself");
  }

  [Fact]
  public void Export_checks_report_the_same_static_gaps_as_the_exporter()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Chart("""
      type: line
      data: revenue.csv
      value_axis:
        reverse: true
      """);
    deck.Write("deck/slides/chart.yaml", """
      layout: content
      title: Gaps
      elements:
        - id: chart
          chart: revenue
          frame: [40, 120, 400, 260]
        - id: ghost
          frame: [460, 120, 200, 40]
          opacity: 0.5
          text: Faded
        - id: corner
          shape: right_triangle
          direction: left
          frame: [460, 180, 100, 80]
      """);

    // Act
    List<Finding> findings = Checks.Export(deck.Load());

    // Assert
    List<string> messages = findings.Select(finding => finding.Message).ToList();
    messages.ShouldContain("a reversed value axis isn't exported, so it runs bottom up in PowerPoint");
    messages.ShouldContain("opacity on an element with no fill isn't exported");
    messages.ShouldContain("a right triangle facing left exports facing right, as PowerPoint has no such shape and a " +
      "turn moves its right angle");
  }

  [Fact]
  public void A_decorative_element_is_left_out_of_the_geometry_checks()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: watermark
          shape: rectangle
          frame: [600, 300, 500, 400]
          decorative: true
        - id: note
          text: Across the watermark
          frame: [500, 350, 200, 40]
        - id: aside
          text: Beside the watermark
          frame: [602, 100, 140, 30]
      """);
    Presentation presentation = deck.Load();

    // Act
    List<Finding> findings = Checks.Geometry(presentation);

    // Assert
    presentation.Slides.ShouldAllBe(slide => slide.Error == null);
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void A_grown_box_runs_off_the_slide_by_its_measured_height()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: notes
          text: Notes
          fit: grow
          frame: [40, 400, 430, 40]
      """);
    var measurement = new Measurement([], [new BoxMeasure("two", "notes", "slide", "grow", 9, [9], 0, null, 180)]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/notes");
    finding.Message.ShouldBe("runs 40pt past the slide's bottom edge");
  }

  [Fact]
  public void A_widened_box_runs_off_the_slide_by_its_measured_width()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: label
          text: A label far longer than its frame
          fit: grow
          wrap: false
          frame: [600, 200, 100, 20]
      """);
    var measurement = new Measurement([],
      [new BoxMeasure("two", "label", "slide", "grow", 1, [1], 0, null, 20) { Left = 600, Width = 400 }]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement);

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/label");
    finding.Message.ShouldBe("runs 40pt past the slide's right edge");
  }

  [Fact]
  public void A_layout_element_off_the_slide_is_reported_once()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/one.yaml", "layout: content\ntitle: Hello");
    string layout = File.ReadAllText(deck.Folder.PathTo("theme/layouts/content.yaml"));
    deck.Write("theme/layouts/content.yaml", layout.Replace("frame: [860, 510, 60, 16]", "frame: [900, 510, 80, 16]"));

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("one/page");
    finding.Message.ShouldBe("runs 20pt past the slide's right edge, on 2 slides from the layout");
  }

  [Fact]
  public void A_load_error_stopping_the_presentation_is_a_finding_with_its_file_line_and_topic()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("theme/styles.yaml", DeckFixture.Styles.Replace("  size: 16\n", ""));

    // Act
    Finding finding = Checks.Structure(deck.Error());

    // Assert
    finding.Where.ShouldBe("presentation");
    finding.Message.ShouldBe("text needs size: every default is in the theme");
    (finding.File, finding.Topic).ShouldBe(("theme/styles.yaml", "styles"));
  }

  [Fact]
  public void Since_a_revision_a_finding_is_new_unless_the_same_kind_was_on_the_same_element_before()
  {
    // Arrange
    var overflow = new Finding("error", "text", "revenue/takeaway", "text runs past its frame by 2pt, at 3 lines");
    var worse = overflow with { Message = "text runs past its frame by 9pt, at 4 lines" };
    var elsewhere = overflow with { Where = "revenue/title" };
    var fixedOne = new Finding("warning", "geometry", "cover/logo", "logo sits 1pt off the grid");

    // Act
    (List<Finding> introduced, List<Finding> gone) = Checks.Since([overflow, fixedOne], [worse, elsewhere]);

    // Assert
    introduced.ShouldBe([elsewhere]);
    gone.ShouldBe([fixedOne]);
  }

  [Fact]
  public void A_row_inside_a_box_with_unequal_gaps_is_uneven()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: owners
          shape: rectangle
          frame: [40, 190, 250, 130]
        - { id: first, shape: rectangle, frame: [70, 220, 60, 20] }
        - { id: second, shape: rectangle, frame: [140, 220, 50, 20] }
        - { id: third, shape: rectangle, frame: [210, 220, 50, 20] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/owners");
    finding.Message.ShouldBe("its row of first, second and third is uneven: gaps of 10 and 20pt");
  }

  [Fact]
  public void A_row_whose_middle_item_is_off_its_box_centre_line_is_uneven()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: owners
          shape: rectangle
          frame: [40, 190, 250, 130]
        - { id: core, shape: rectangle, frame: [61, 220, 84, 14] }
        - { id: switch, shape: rectangle, frame: [161, 218, 36, 18] }
        - { id: chirisa, shape: rectangle, frame: [213, 221, 57, 12] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/owners");
    finding.Message.ShouldBe("its row of core, switch and chirisa is uneven: switch sits 14pt right of the box's " +
      "centre line");
  }

  [Fact]
  public void An_even_row_centred_in_its_box_with_equal_gaps_is_even()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: lenders
          shape: rectangle
          frame: [40, 190, 250, 130]
        - { id: first, shape: rectangle, frame: [57, 220, 40, 20] }
        - { id: second, shape: rectangle, frame: [109, 222, 50, 16] }
        - { id: third, shape: rectangle, frame: [171, 220, 30, 20] }
        - { id: fourth, shape: rectangle, frame: [213, 218, 64, 24] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void A_row_of_four_whose_middle_gap_is_off_its_box_centre_line_is_uneven()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - id: lenders
          shape: rectangle
          frame: [40, 190, 250, 130]
        - { id: first, shape: rectangle, frame: [50, 220, 40, 20] }
        - { id: second, shape: rectangle, frame: [102, 222, 50, 16] }
        - { id: third, shape: rectangle, frame: [164, 220, 30, 20] }
        - { id: fourth, shape: rectangle, frame: [206, 218, 64, 24] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldHaveSingleItem().Message.ShouldBe("its row of first, second, third and fourth is uneven: the gap " +
      "between second and third sits 7pt left of the box's centre line");
  }

  [Fact]
  public void Rows_outside_a_box_pairs_and_text_with_nothing_drawn_around_it_are_not_rows()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Results
      elements:
        - { id: loose_1, shape: rectangle, frame: [60, 120, 60, 20] }
        - { id: loose_2, shape: rectangle, frame: [130, 120, 50, 20] }
        - { id: loose_3, shape: rectangle, frame: [200, 120, 50, 20] }
        - id: pair
          shape: rectangle
          frame: [40, 190, 250, 130]
        - { id: left, shape: rectangle, frame: [70, 220, 60, 20] }
        - { id: right, shape: rectangle, frame: [140, 220, 50, 20] }
        - id: card
          shape: rectangle
          frame: [400, 190, 250, 130]
        - { id: label_1, text: One, frame: [420, 220, 60, 20] }
        - { id: label_2, text: Two, frame: [490, 220, 50, 20] }
        - { id: label_3, text: Three, frame: [560, 220, 50, 20] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load());

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Internal_dividers_with_both_ends_on_a_box_border_do_not_run_through_it()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Matrix
      elements:
        - id: frame_box
          shape: rectangle
          frame: [100, 120, 400, 260]
        - id: mid_v
          line: { from: [300, 120], to: [300, 380] }
        - id: mid_h
          line: { from: [100, 250], to: [500, 250] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("runs through")).ToList();

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void A_line_spanning_border_to_border_across_a_text_shape_still_runs_through_it()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Text shape
      elements:
        - id: card
          shape: rectangle
          frame: [100, 120, 200, 100]
          text: Summary
        - id: slash
          line: { from: [100, 170], to: [300, 170] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("runs through")).ToList();

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/slash");
    finding.Message.ShouldBe("runs through card");
  }

  [Fact]
  public void Cards_holding_only_bare_text_are_not_backdrops_for_crossings_or_straddling_overlaps()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: KPI tiles
      elements:
        - id: tile_a
          shape: rectangle
          frame: [40, 120, 180, 100]
        - id: label_a
          text: Revenue
          frame: [56, 132, 120, 20]
        - id: tile_b
          shape: rectangle
          frame: [236, 120, 180, 100]
        - id: label_b
          text: Margin
          frame: [252, 132, 120, 20]
        - id: badge
          shape: rectangle
          frame: [180, 165, 100, 40]
          text: New
        - id: wire
          line: { from: [48, 90], to: [48, 250] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("overlaps") || finding.Message.StartsWith("runs through"))
      .ToList();

    // Assert
    findings.Select(finding => $"{finding.Where} {finding.Message}").ShouldBe(
    [
      "two/badge overlaps tile_a by 40 × 40pt",
      "two/badge overlaps tile_b by 44 × 40pt",
      "two/wire runs through tile_a"
    ]);
  }

  [Fact]
  public void Connectors_crossing_backdrop_lanes_are_not_flagged_while_foreground_crossings_still_are()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Swimlanes
      elements:
        - id: lane_top
          shape: rectangle
          frame: [40, 120, 800, 70]
        - id: lane_mid
          shape: rectangle
          frame: [40, 196, 800, 70]
        - id: lane_bot
          shape: rectangle
          frame: [40, 272, 800, 70]
        - id: step_top
          shape: rectangle
          frame: [120, 130, 80, 50]
          text: Start
        - id: step_mid
          shape: rectangle
          frame: [280, 206, 80, 50]
          text: Middle
        - id: step_bot
          shape: rectangle
          frame: [120, 282, 80, 50]
          text: End
        - id: clear_link
          line: { from: [160, 180], to: [160, 282] }
        - id: blocked_link
          line: { from: [320, 155], to: [320, 310] }
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("runs through")).ToList();

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/blocked_link");
    finding.Message.ShouldBe("runs through step_mid");
  }

  [Fact]
  public void A_card_straddling_adjacent_backdrop_lanes_is_not_an_overlap_while_overhangs_and_foreground_overlaps_still_are()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Swimlanes
      elements:
        - id: lane_a
          shape: rectangle
          frame: [40, 120, 800, 70]
        - id: lane_b
          shape: rectangle
          frame: [40, 196, 800, 70]
        - id: card_a
          shape: rectangle
          frame: [100, 130, 80, 50]
          text: Step A
        - id: card_b
          shape: rectangle
          frame: [100, 206, 80, 50]
          text: Step B
        - id: shared
          shape: rectangle
          frame: [240, 130, 80, 126]
          text: Shared
        - id: overhang
          shape: rectangle
          frame: [780, 130, 80, 50]
          text: Overhang
        - id: collide
          shape: rectangle
          frame: [160, 140, 60, 30]
          text: Collide
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("overlaps")).ToList();

    // Assert
    findings.Select(finding => $"{finding.Where} {finding.Message}").ShouldBe(
    [
      "two/overhang overlaps lane_a by 60 × 50pt",
      "two/collide overlaps card_a by 20 × 30pt"
    ]);
  }

  [Fact]
  public void A_card_clipping_separated_backdrop_panels_is_still_flagged_as_overlapping()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Separated panels
      elements:
        - id: panel_a
          shape: rectangle
          frame: [40, 120, 240, 110]
        - id: panel_b
          shape: rectangle
          frame: [360, 270, 240, 110]
        - id: card_a
          shape: rectangle
          frame: [60, 140, 80, 40]
          text: Alpha
        - id: card_b
          shape: rectangle
          frame: [500, 320, 80, 40]
          text: Beta
        - id: bridge
          shape: rectangle
          frame: [220, 200, 180, 100]
          text: Bridge
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.StartsWith("overlaps")).ToList();

    // Assert
    findings.Select(finding => $"{finding.Where} {finding.Message}").ShouldBe(
    [
      "two/bridge overlaps panel_a by 60 × 30pt",
      "two/bridge overlaps panel_b by 40 × 30pt"
    ]);
  }

  [Fact]
  public void Column_aligned_rows_inside_a_swimlane_are_not_uneven()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Swimlanes
      elements:
        - id: phase_1
          shape: rectangle
          frame: [100, 90, 80, 24]
          text: One
        - id: phase_2
          shape: rectangle
          frame: [260, 90, 80, 24]
          text: Two
        - id: phase_3
          shape: rectangle
          frame: [580, 90, 80, 24]
          text: Three
        - id: lane
          shape: rectangle
          frame: [40, 130, 800, 80]
        - id: step_1
          shape: rectangle
          frame: [100, 145, 80, 50]
          text: First
        - id: step_2
          shape: rectangle
          frame: [260, 145, 80, 50]
          text: Second
        - id: step_3
          shape: rectangle
          frame: [580, 145, 80, 50]
          text: Third
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.Contains("uneven")).ToList();

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void One_wide_external_header_matching_two_cards_does_not_exempt_an_uneven_row()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Wide header
      elements:
        - id: banner
          shape: rectangle
          frame: [100, 90, 400, 24]
          text: Banner
        - id: lane
          shape: rectangle
          frame: [40, 130, 800, 80]
        - id: step_1
          shape: rectangle
          frame: [100, 145, 80, 50]
          text: First
        - id: step_2
          shape: rectangle
          frame: [260, 145, 80, 50]
          text: Second
        - id: step_3
          shape: rectangle
          frame: [580, 145, 80, 50]
          text: Third
      """);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load())
      .Where(finding => finding.Message.Contains("uneven")).ToList();

    // Assert
    Finding finding = findings.ShouldHaveSingleItem();
    finding.Where.ShouldBe("two/lane");
  }

  [Fact]
  public void An_evenly_spaced_row_left_aligned_or_beside_its_box_text_is_not_off_centre()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Left-aligned groups
      elements:
        - id: inset_box
          shape: rectangle
          insets: [12, 6, 12, 6]
          frame: [40, 120, 260, 80]
        - { id: inset_1, shape: rectangle, frame: [52, 150, 20, 20] }
        - { id: inset_2, shape: rectangle, frame: [78, 150, 20, 20] }
        - { id: inset_3, shape: rectangle, frame: [104, 150, 20, 20] }
        - id: heading_box
          shape: rectangle
          frame: [340, 120, 260, 80]
        - { id: heading, text: Channels, align: left, frame: [360, 130, 180, 18] }
        - { id: head_1, shape: rectangle, frame: [360, 156, 20, 20] }
        - { id: head_2, shape: rectangle, frame: [386, 156, 20, 20] }
        - { id: head_3, shape: rectangle, frame: [412, 156, 20, 20] }
        - id: inline_box
          shape: rectangle
          frame: [40, 240, 268, 42]
          text: "      WhatsApp, Slack or Chat"
        - { id: inline_1, shape: rectangle, frame: [60, 246, 14, 14] }
        - { id: inline_2, shape: rectangle, frame: [78, 246, 14, 14] }
        - { id: inline_3, shape: rectangle, frame: [96, 246, 14, 14] }
      """);
    var measurement = new Measurement([],
      [new BoxMeasure("two", "inline_box", "slide", "none", 1, [1], 0, null, null, Ink: [[60, 246, 220, 14]])]);

    // Act
    List<Finding> findings = Checks.Geometry(deck.Load(), measurement)
      .Where(finding => finding.Message.Contains("uneven")).ToList();

    // Assert
    findings.ShouldBeEmpty();
  }

  [Fact]
  public void Export_gaps_ignore_hidden_waterfall_point_labels_and_catch_bold_override()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/charts/bridge.csv", """
      bridge,Start,Gain,End
      Value,100,20,120
      """);
    deck.Write("deck/charts/bridge.yaml", """
      type: waterfall
      data: bridge.csv
      totals: [Start, End]
      data_labels:
        show: value
        color: dark1
        bold: true
      series:
        Value:
          points:
            Gain:
              data_labels:
                show: none
      """);
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Bridge
      elements:
        - id: bridge
          chart: bridge
          frame: [40, 120, 600, 320]
      """);

    // Act
    Presentation hiddenDeck = deck.Load();
    hiddenDeck.Slides.ShouldAllBe(slide => slide.Error == null);
    List<Finding> hidden = Checks.Export(hiddenDeck);
    deck.Write("deck/charts/bridge.yaml", """
      type: waterfall
      data: bridge.csv
      totals: [Start, End]
      data_labels:
        show: value
        color: dark1
        bold: true
      series:
        Value:
          points:
            Gain:
              data_labels:
                bold: false
      """);
    Presentation overriddenDeck = deck.Load();
    overriddenDeck.Slides.ShouldAllBe(slide => slide.Error == null);
    List<Finding> overridden = Checks.Export(overriddenDeck);

    // Assert
    hidden.ShouldNotContain(finding => finding.Message.Contains("waterfall"));
    overridden.ShouldContain(finding => finding.Message == ExportGaps.WaterfallPointLabel);
  }

  [Fact]
  public void Geometry_on_a_slide_of_hundreds_of_boxes_takes_moments()
  {
    // Arrange
    using var deck = new DeckFixture();
    var boxes = new StringBuilder("layout: content\nelements:\n");
    for (int index = 0; index < 400; index++)
    {
      boxes.Append($"  - {{ id: b{index}, shape: rectangle, frame: [{index % 20 * 45 + 3.3}, {index / 20 * 25 + 1.7}, 40, 20] }}\n");
    }
    deck.Write("deck/slides/two.yaml", boxes.ToString());
    Presentation presentation = deck.Load();
    var clock = System.Diagnostics.Stopwatch.StartNew();

    // Act
    Checks.Geometry(presentation);

    // Assert
    clock.Elapsed.ShouldBeLessThan(TimeSpan.FromSeconds(15));
  }

  [Fact]
  public void Unreferenced_slides_charts_tables_and_csvs_are_warnings()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/leftover.yaml", "layout: content\ntitle: Cut\n");
    deck.Write("deck/slides/pick-a.yaml", "layout: content\ntitle: A\n");
    deck.Write("deck/slides/pick-b.yaml", "layout: content\ntitle: B\n");
    deck.Write("deck/picks.yaml", """
      - id: p1
        by: Agent
        date: 2026-12-02 10:00
        rev: 3f9a1c2
        variants:
          - slide: pick-a
            intent: Option A
          - slide: pick-b
            intent: Option B
      """);
    deck.Write("deck/charts/used.csv", "a,b\nx,1\n");
    deck.Write("deck/charts/used.yaml", "type: clustered_column\ndata: used.csv\n");
    deck.Write("deck/charts/old.csv", "a,b\nx,1\n");
    deck.Write("deck/charts/old.yaml", "type: clustered_column\ndata: old.csv\n");
    deck.Write("deck/tables/used.csv", "a,b\nx,1\n");
    deck.Write("deck/tables/used.yaml", "data: used.csv\n");
    deck.Write("deck/tables/old.csv", "a,b\nx,1\n");
    deck.Write("deck/tables/old.yaml", "data: old.csv\n");
    deck.Write("deck/slides/two.yaml", """
      layout: content
      title: Used
      elements:
        - id: chart
          chart: used
          frame: [40, 120, 400, 300]
        - id: table
          table: used
          frame: [480, 120, 400, 300]
      """);

    // Act
    List<Finding> findings = Checks.Structure(deck.Load());

    // Assert
    findings.Select(finding => (finding.Level, finding.Where)).ShouldBe(
    [
      ("warning", "slides/leftover.yaml"),
      ("warning", "charts/old.yaml"),
      ("warning", "tables/old.yaml"),
      ("warning", "charts/old.csv"),
      ("warning", "tables/old.csv")
    ]);
  }

  [Fact]
  public void Unreferenced_charts_and_tables_wait_when_a_slide_fails_to_load()
  {
    // Arrange
    using var deck = new DeckFixture();
    deck.Write("deck/slides/leftover.yaml", "layout: content\ntitle: Cut\n");
    deck.Write("deck/charts/used.csv", "a,b\nx,1\n");
    deck.Write("deck/charts/used.yaml", "type: clustered_column\ndata: used.csv\n");
    deck.Write("deck/slides/two.yaml", "layout: nonexistent\n");

    // Act
    List<Finding> findings = Checks.Structure(deck.Load());

    // Assert
    findings.ShouldContain(finding => finding.Level == "error" && finding.Where == "two");
    findings.ShouldContain(finding => finding.Level == "warning" && finding.Where == "slides/leftover.yaml");
    findings.ShouldNotContain(finding => finding.Where.StartsWith("charts/", StringComparison.Ordinal));
  }


}