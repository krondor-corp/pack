terraform {
  cloud {
    organization = "pack-org"

    workspaces {
      name = "pack-container-registry"
    }
  }
}
