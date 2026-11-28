# Pack the official SVG files without changing their paths or geometry.
# ruby pack.rb /path/to/package/inline-svg
source = ARGV.fetch(0)

%w[outlined filled twotone].each do |style|
  icons = Dir.glob(File.join(source, style, "*.svg")).sort_by { |path| File.basename(path, ".svg") }
  abort "missing #{style} SVGs in #{source}" if icons.empty?

  File.open(File.join(__dir__, "#{style}.tsv"), "wb") do |output|
    icons.each do |path|
      name = File.basename(path, ".svg")
      # Add the SVG namespace required when parsing outside an HTML document.
      svg = File.binread(path).strip.gsub(/[\r\n\t]/, " ").sub(/\A<svg\b/, '<svg xmlns="http://www.w3.org/2000/svg"')
      output.write("#{name}\t#{svg}\n")
    end
  end
end
