using Microsoft.UI.Xaml.Markup;

namespace Chartizer;

/// <summary>A text from the core's table (words.rs) in XAML: Text="{local:Word Key=compare}".</summary>
[MarkupExtensionReturnType(ReturnType = typeof(string))]
public sealed partial class Word : MarkupExtension
{
    public string Key { get; set; } = "";

    protected override object ProvideValue() => MainWindow.W(Key);
}
