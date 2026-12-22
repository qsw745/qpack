cask "qpack" do
  arch arm: "aarch64", intel: "x64"

  on_arm do
    version "0.2.3"
    sha256 "91212f3e2f81acb806aa155c43d2ee35d66ea61cfe92e3ef3dbca2685f5be018"
  end
  on_intel do
    version "0.2.3"
    sha256 "d172a7bc9e31b638352b2ccef52270e7c32406194f764bc619dc84383fc66336"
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
