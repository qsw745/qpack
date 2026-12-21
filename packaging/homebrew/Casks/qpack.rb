cask "qpack" do
  arch arm: "aarch64", intel: "x64"

  on_arm do
    version "0.2.1"
    sha256 "bb36c240a9f39245469156a377f7d1fd161bb6fa8aba14c2c3ed3451444848b3"
  end
  on_intel do
    version "0.2.1"
    sha256 "1d78269413621092cf9a832447be4f82293068f0b6f299c634007dd8242ce0da"
  end

  url "https://qisw.top/qpack/releases/QPack_#{version}_#{arch}_homebrew.zip"
  name "QPack"
  desc "带中文编码检测与智能解压的压缩工具"
  homepage "https://qisw.top/qpack/"

  depends_on macos: :monterey

  app "QPack.app"

  zap trash: [
    "~/Library/Application Support/com.qpack.app",
    "~/Library/Preferences/com.qpack.app.plist",
    "~/Library/Caches/com.qpack.app",
    "~/Library/Services/使用 QPack 智能解压.workflow",
    "~/Library/Services/使用 QPack 快速压缩.workflow",
  ]
end
